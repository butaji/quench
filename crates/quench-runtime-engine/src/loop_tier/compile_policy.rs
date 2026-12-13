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
    let _mark = quench_runtime::trace::CompileMark::begin(
        "b-jit",
        "region",
        site.function(),
        region.header,
        || site.span() as usize,
    );
    machine.host.before_native_compilation();
    let observation = region_facts(cx, machine, r, region, site.function());
    let started = start_region(cx, machine, site, region, tier, &observation);
    if let Ok(pending) = &started {
        let (watch, callees) = pending.native_calls();
        machine.programs.note_pending_native_calls(&watch, callees);
    }
    machine.host.after_native_compilation();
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
) -> crate::compiled::Observation {
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    crate::compiled::Observation {
        native_field_loads: native_field_loads(machine, None, region),
        store_loads: native_store_loads(machine, region, r),
        entry_types: entry_types(region, r),
        string_entries: string_registers(machine, r, region),
        operand_kinds: machine.region_operand_kinds(
            machine.active.program,
            function,
            region.header as usize..=region.backedge as usize,
        ),
        typed_rows: (region.header as usize..=region.backedge as usize)
            .map(|pc| own.and_then(|view| crate::dispatch_fast::typed_element_kind(view, pc)))
            .collect(),
    }
}

/// Only field bases need string observations. Their reads follow the string
/// prototype and cannot establish an object shape (`loop_shapes`).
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
    field_bases
        .filter(|register| machine.heap_reads().is_string(r.get(*register)))
        .collect()
}

/// Starts the BaseJIT compile from the observed facts.
fn start_region(
    cx: *mut LaneContext,
    machine: &mut Vm,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &LoopTier,
    observation: &crate::compiled::Observation,
) -> Result<crate::compiled::PendingOsrRegion, crate::compiled::Refusal> {
    let program = machine.programs.get(machine.active.program);
    let program = program.as_deref();
    let function = site.function();
    let admitted =
        crate::compiled::admission::specialize(crate::compiled::admission::UnitRequest {
            kind: crate::compiled::admission::UnitKind::Region(
                machine.heap_reads().memory_policy(),
            ),
            facts: Default::default(),
        })
        .compiled()
        .is_some();
    let program = program.ok_or(crate::compiled::Refusal::NoUnit)?;
    if !admitted {
        return Err(crate::compiled::Refusal::NoTier);
    }
    let calls = region_calls(cx, machine, program, function);
    let stores = machine.specialized && program.specialized;
    crate::compiled::start_osr_region(crate::compiled::LoopCompile {
        region,
        views: tier.views,
        observation,
        tiers: machine.programs.tiers(),
        program,
        function_id: function,
        helpers: crate::compiled::process_lane_helpers(),
        global_reads: &mut |unit, table| machine.global_table(program, function, unit, table),
        widened: &tier.widened,
        stores,
        calls,
    })
}
