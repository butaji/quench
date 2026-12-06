//! When a loop region compiles: the base, unstarted and ultra tiers' admission and the compile step that runs them.

use super::*;

/// Counts a compilation of `site`'s region, in the tier and, with diagnostics, at the site.
fn count_compilation(tier: &mut LoopTier, site: &LoopSite) {
    tier.compilations += 1;
    crate::compiled::base_region::count(crate::compiled::base_region::Event::Compiled);
    if site.diagnostics {
        site.counters
            .compile_attempts
            .set(site.counters.compile_attempts.get().saturating_add(1));
    }
}
/// The type each of the region's entry registers holds in the running activation's registers `r`, by
/// register: `Type::INT32` for an int32, `Type::NUMBER` for another Number, `Type::ANY` otherwise.
fn entry_types(
    region: &crate::compiled::LoopRegion,
    r: Registers,
) -> Vec<quench_runtime::typed_ir::Type> {
    let entries: Vec<(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::Type,
    )> = region
        .entry_registers()
        .map(|register| {
            let value = r.get(register);
            let ty = if value.as_int().is_some() {
                quench_runtime::typed_ir::Type::INT32
            } else if value.as_number().is_some() {
                quench_runtime::typed_ir::Type::NUMBER
            } else {
                quench_runtime::typed_ir::Type::ANY
            };
            (register, ty)
        })
        .collect();
    let len = entries
        .iter()
        .map(|(register, _)| usize::from(*register) + 1)
        .max()
        .unwrap_or(0);
    let mut types = vec![quench_runtime::typed_ir::Type::ANY; len];
    for (register, ty) in entries {
        types[usize::from(register)] = ty;
    }
    types
}
/// What a region's compile observes of the running activation, owned until the compile starts
/// (`Observation` borrows it).
struct RegionFacts {
    native_field_loads: Vec<Vec<crate::compiled::NativeFieldLoad>>,
    store_loads: Vec<(u16, Vec<crate::compiled::NativeFieldLoad>)>,
    entry_types: Vec<quench_runtime::typed_ir::Type>,
    string_entries: Vec<quench_runtime::bytecode::Register>,
    operand_kinds: Vec<crate::dispatch_fast::operand_feedback::OperandKinds>,
    typed_rows: Vec<Option<quench_runtime::tier_surface::TypedArrayKind>>,
}

impl RegionFacts {
    /// The observation the region's compile starts from.
    fn observation(&self) -> crate::compiled::Observation<'_> {
        crate::compiled::Observation {
            native_field_loads: &self.native_field_loads,
            store_loads: &self.store_loads,
            typed_rows: &self.typed_rows,
            entry_types: &self.entry_types,
            string_entries: &self.string_entries,
            operand_kinds: &self.operand_kinds,
        }
    }
}

/// Starts compiling `site`'s region over the tier's element views from the running activation,
/// and looks for its code at once: a code generator without its own thread has it ready.
pub(crate) fn loop_compile_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &mut LoopTier,
) {
    if !cfg!(feature = "jit") {
        return; // no run-time compile without the JIT: the loop stays on its image body or the lane
    }
    count_compilation(tier, site);
    // SAFETY: the lane's VM is live, and nothing borrows it across the call.
    let machine = unsafe { vm(cx) };
    // The tier of this compile: b-jit first, u-jit once the loop's native iterations repay it (`base_region`).
    // A loop whose iterations leave natively takes the stencil tier alone (`LoopRegion::stencil_only`), never promoted.
    let base = compiles_base(machine.program_state.programs.tiers(), site, region, tier);
    tier.base = false;
    let _mark = quench_runtime::trace::CompileMark::begin(
        if base { "b-jit" } else { "u-jit" },
        "region",
        site.function(),
        u32::from(region.header),
        || site.span() as usize,
    );
    tier.promote_at = promotion_at(machine.program_state.programs.tiers(), site, region, tier);
    machine.core.host.before_native_compilation();
    let facts = region_facts(cx, machine, r, region, site.function(), base);
    let started = start_region(cx, machine, site, region, tier, base, &facts);
    if let Some(pending) = &started {
        let (watch, callees) = pending.native_calls();
        machine
            .program_state
            .programs
            .note_pending_native_calls(&watch, callees);
    }
    machine.core.host.after_native_compilation();
    tier.start(started, machine, site);
}

/// The facts of the running activation a region's compile starts from, observed for `function`:
/// the loads and stores its native code makes, the entry types, the string registers and the
/// operand kinds and typed rows of its instructions.
fn region_facts(
    cx: *mut LaneContext,
    machine: &Vm,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    function: u32,
    base: bool,
) -> RegionFacts {
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    RegionFacts {
        native_field_loads: native_field_loads(machine, own.filter(|_| !base), region),
        store_loads: native_store_loads(machine, region, r),
        entry_types: entry_types(region, r),
        string_entries: string_registers(machine, r, region),
        operand_kinds: machine.region_operand_kinds(
            machine.program_state.active_program,
            function,
            region.header as usize..=region.backedge as usize,
        ),
        typed_rows: (region.header as usize..=region.backedge as usize)
            .map(|pc| own.and_then(|view| crate::dispatch_fast::typed_element_kind(view, pc)))
            .collect(),
    }
}

/// The registers holding strings where a region's compile begins: its entry registers, the bases of
/// its unfielded arrays, and the bases of its field reads. A string there takes the string row
/// (`Lowering::string_or_row`), so it is sampled here too.
fn string_registers(
    machine: &Vm,
    r: Registers,
    region: &crate::compiled::LoopRegion,
) -> Vec<quench_runtime::bytecode::Register> {
    let field_bases = region.field_reads().filter_map(|(offset, _)| {
        match region.instructions()[offset as usize].field_lookup() {
            Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => base.register_index(),
            _ => None,
        }
    });
    region
        .entry_registers()
        .chain(
            region
                .arrays
                .iter()
                .filter(|array| array.field.is_none())
                .map(|array| array.register),
        )
        .chain(field_bases)
        .filter(|register| machine.heap_reads().is_string(r.get(*register)))
        .collect()
}

/// Starts the region's compile from its observed facts: a b-jit region for `base`, else a u-jit one.
fn start_region(
    cx: *mut LaneContext,
    machine: &mut Vm,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &LoopTier,
    base: bool,
    facts: &RegionFacts,
) -> Option<crate::compiled::PendingOsrRegion> {
    let program = machine
        .program_state
        .programs
        .get(machine.program_state.active_program);
    let program = program.as_deref();
    let function = site.function();
    let (calls, stores) = region_plans(cx, machine, program, function, base);
    let admitted =
        crate::compiled::admission::specialize(crate::compiled::admission::UnitRequest {
            kind: crate::compiled::admission::UnitKind::Region(
                machine.heap_reads().memory_policy(),
            ),
            facts: Default::default(),
        })
        .compiled();
    program.zip(admitted).and_then(|(program, admitted)| {
        crate::compiled::start_osr_region(
            region,
            tier.views,
            &facts.observation(),
            machine.program_state.programs.tiers(),
            program,
            function,
            crate::compiled::process_lane_helpers(),
            &mut |unit, table| machine.global_table(program, function, unit, table),
            (&tier.widened, stores.as_ref()),
            calls,
            base,
            admitted,
            online_constants(cx, base),
        )
    })
}

/// The calls and the in-place store atoms a region's compile plans from. A b-jit region inlines the
/// calls its sites recorded, a Cranelift region calls the callees its sites reached by their entries,
/// and stores run in place for the atoms no method cache names, while the VM and the program run specialized.
fn region_plans(
    cx: *mut LaneContext,
    machine: &mut Vm,
    program: Option<&ResidualProgram>,
    function: u32,
    base: bool,
) -> (
    crate::compiled::RegionCalls,
    Option<quench_runtime::vm::method_cache::AtomBits>,
) {
    let calls = program
        .map(|program| {
            if base {
                region_calls(cx, machine, program, function)
            } else {
                unit_region_calls(cx, machine, program, function)
            }
        })
        .unwrap_or_default();
    let stores = program
        .filter(|program| machine.core.specialized && program.specialized)
        .map(|_| machine.field_state.method_cache_atoms.bits().clone());
    (calls, stores)
}

/// The constants a u-jit region folds Stable facts over, under its code's dependencies, as a lane
/// body does (`Division::Online`); a b-jit region folds none.
fn online_constants(cx: *mut LaneContext, base: bool) -> Option<crate::compiled::OsrOnline> {
    if base {
        return None;
    }
    Some(crate::compiled::OsrOnline {
        constants: unsafe { vm(cx) }
            .programs
            .constants(unsafe { vm(cx) }.active_program)
            .to_vec(),
    })
}
/// Whether the site's next compile is a b-jit region: the stencil tier's own loop, a demoted site (`LoopTier::demoted`),
/// or one not yet repaid at u-jit (`loop_model::base_region`); a site BaseJIT declined in the default mode compiles as a
/// u-jit region (`LoopTier::stencil_declined`).
fn compiles_base(
    tiers: &quench_runtime::vm::tier_policy::Tiers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &LoopTier,
) -> bool {
    region.stencil_only
        || (!tier.stencil_declined
            && (tier.demoted
                || crate::compiled::loop_model::base_region(tiers, site.span(), tier.iterations)))
}
/// The iterations at which the site's b-jit region moves to u-jit (`loop_model::promotion_taken`): never for the stencil
/// tier's own loop, nor for a demoted site, which keeps its b-jit region (`LoopTier::demotes`).
fn promotion_at(
    tiers: &quench_runtime::vm::tier_policy::Tiers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &LoopTier,
) -> Option<u64> {
    crate::compiled::loop_model::promotion_taken(tiers, site.span())
        .filter(|_| !region.stencil_only && !tier.demoted)
}
