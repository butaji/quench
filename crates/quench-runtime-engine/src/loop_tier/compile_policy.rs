//! When a loop region compiles: the base, unstarted and ultra tiers' admission and the compile step that runs them.

use super::*;

/// Counts a compilation of `site`'s region, in the tier and, with diagnostics, at the site.
pub(super) fn count_compilation(tier: &mut LoopTier, site: &LoopSite) {
    tier.compilations += 1;
    crate::compiled::base_region::count(crate::compiled::base_region::Event::Compiled);
    if site.diagnostics {
        site.compile_attempts
            .set(site.compile_attempts.get().saturating_add(1));
    }
}
/// The type each of the region's entry registers holds in the running activation's registers `r`, by
/// register: `Type::INT32` for an int32, `Type::NUMBER` for another Number, `Type::ANY` otherwise.
pub(super) fn entry_types(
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
    number_arrays: &[(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::Type,
    )],
    int_entries: &[(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::IntRange,
    )],
    typed_captures: &[u16],
    int_captures: &[u16],
) {
    if !cfg!(feature = "jit") {
        return; // no run-time compile without the JIT: the loop stays on its image body or the lane
    }
    count_compilation(tier, site);
    // SAFETY: the lane's VM is live, and nothing borrows it across the call.
    let machine = unsafe { vm(cx) };
    // The tier of this compile: b-jit first, u-jit once the loop's native iterations repay it (`base_region`).
    // A loop whose iterations leave natively takes the stencil tier alone (`LoopRegion::stencil_only`), never promoted.
    let base = compiles_base(machine.programs.tiers(), site, region, tier);
    tier.base = base && !crate::compiled::admission::stencil_regions();
    let _mark = quench_runtime::trace::CompileMark::begin(
        if base { "b-jit" } else { "u-jit" },
        "region",
        site.function(),
        u32::from(region.header),
        || site.span() as usize,
    );
    tier.promote_at = promotion_at(machine.programs.tiers(), site, region, tier);
    let program = machine.programs.get(machine.active_program);
    let function = site.function();
    let helpers = crate::compiled::process_lane_helpers();
    machine.host.before_native_compilation();
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    let (native_field_loads, store_loads) = (
        native_field_loads(machine, own.filter(|_| !base), region),
        native_store_loads(machine, region, r),
    );
    let types = entry_types(region, r);
    let strings = loop_string_entries(machine, r, region);
    // The kind each loop array holds at entry: a typed array's accesses then keep one arm
    // (`ElementViews::Typed`), where a region of mixed kinds would walk every kind per access.
    let typed_kinds = loop_typed_array_kinds(machine, r, region);
    let operand_kinds = machine.region_operand_kinds(
        machine.active_program,
        function,
        region.header as usize..=region.backedge as usize,
    );
    let typed_rows = loop_typed_rows(own, region);
    let frame_captures = loop_frame_captures(machine, region);
    // A construction site's plan, where the region may keep its receiver as its field values.
    let construct_plans = |function: u32, pc: u32| {
        super::unit_targets_in_lane(cx, function, pc)
            .first()
            .and_then(|target| target.identity())
            .and_then(|callee| super::scalar_construct_plan(unsafe { vm(cx) }, callee))
    };
    let observation = crate::compiled::Observation {
        native_field_loads: &native_field_loads,
        store_loads: &store_loads,
        number_arrays,
        abandoned: &tier.abandoned,
        int_entries,
        typed_captures,
        int_captures,
        typed_kinds: &typed_kinds,
        typed_rows: &typed_rows,
        entry_types: &types,
        string_entries: &strings,
        operand_kinds: &operand_kinds,
        entry_bounds: !tier.unbounded,
        frame_captures: &frame_captures,
        construct_plans: Some(&construct_plans),
    };
    let policy = machine.heap_reads().memory_policy();
    // A BaseJIT region inlines the calls its sites recorded.
    // A Cranelift region calls the callees its sites reached by their entries.
    let calls = program
        .as_deref()
        .map(|program| {
            if base {
                region_calls(cx, machine, program, function)
            } else {
                unit_region_calls(cx, machine, program, function)
            }
        })
        .unwrap_or_default();
    // Stores run in place for the atoms no method cache names, while the VM and the program run specialized.
    let stores = program
        .as_deref()
        .filter(|program| machine.specialized && program.specialized)
        .map(|_| machine.method_cache_atoms.bits().clone());
    let admitted =
        crate::compiled::admission::specialize(crate::compiled::admission::UnitRequest {
            kind: crate::compiled::admission::UnitKind::Region(policy),
            facts: Default::default(),
        })
        .compiled();
    let started = program
        .as_deref()
        .zip(admitted)
        .and_then(|(program, admitted)| {
            crate::compiled::start_osr_region(
                region,
                tier.views,
                &observation,
                machine.programs.tiers(),
                program,
                function,
                helpers,
                &mut |unit, table| machine.global_table(program, function, unit, table),
                (&tier.widened, stores.as_ref()),
                calls,
                base,
                admitted,
                // A Cranelift region folds Stable facts under its code's dependencies, as a lane body does (`Division::Online`).
                if base {
                    None
                } else {
                    Some(loop_online_facts(cx, function))
                },
            )
        });
    if let Some(pending) = &started {
        let (watch, callees) = pending.native_calls();
        machine.programs.note_pending_native_calls(&watch, callees);
    }
    machine.host.after_native_compilation();
    // BaseJIT declined the default mode's b-jit region: the site compiles again at once as a u-jit region, from the
    // u-jit region's own inputs (its online facts, its direct callees), never the b-jit region's.
    if recompiles_ultra(region, tier, [base, started.is_none(), admitted.is_some()]) {
        drop(_mark);
        return ultra_compile_when_due(
            cx,
            r,
            site,
            region,
            tier,
            (number_arrays, int_entries),
            (typed_captures, int_captures),
        );
    }
    tier.start(started, machine, site);
}
/// The region's string-valued registers at entry. A loop array's base, or a field read's, is no entry register of the
/// region: its string is sampled here too.
fn loop_string_entries(
    machine: &Vm,
    r: Registers,
    region: &crate::compiled::LoopRegion,
) -> Vec<quench_runtime::bytecode::Register> {
    let field_bases = region.field_reads().keys().filter_map(|offset| {
        match region.instructions()[*offset as usize].field_lookup() {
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
/// The typed-array kind each loop array (other than a field's) holds at entry, by register.
fn loop_typed_array_kinds(
    machine: &Vm,
    r: Registers,
    region: &crate::compiled::LoopRegion,
) -> Vec<(
    quench_runtime::bytecode::Register,
    quench_runtime::tier_surface::TypedArrayKind,
)> {
    region
        .arrays
        .iter()
        .filter(|array| array.field.is_none())
        .filter_map(|array| {
            machine
                .typed_array_kind(r.get(array.register))
                .map(|kind| (array.register, kind))
        })
        .collect()
}
/// The element kind of each instruction of the region's body, from the lane's view of the function.
fn loop_typed_rows(
    own: Option<&quench_runtime::vm::engine_types::LaneView>,
    region: &crate::compiled::LoopRegion,
) -> Vec<Option<quench_runtime::tier_surface::TypedArrayKind>> {
    (region.header as usize..=region.backedge as usize)
        .map(|pc| own.and_then(|view| crate::dispatch_fast::typed_element_kind(view, pc)))
        .collect()
}
/// The capture slots of each frame of the region's inlined calls.
fn loop_frame_captures(machine: &Vm, region: &crate::compiled::LoopRegion) -> Vec<(usize, usize)> {
    region
        .inlining
        .as_deref()
        .map(|inlining| {
            inlining
                .frames
                .iter()
                .map(|frame| machine.callee_capture_slots(frame.callee))
                .collect()
        })
        .unwrap_or_default()
}
/// The online facts a Cranelift region folds under its code's dependencies, as a lane body does (`Division::Online`).
fn loop_online_facts(cx: *mut LaneContext, function: u32) -> crate::compiled::OsrOnline<'static> {
    crate::compiled::OsrOnline {
        atoms: unsafe { vm(cx) }.method_cache_atoms.bits().clone(),
        constants: unsafe { vm(cx) }
            .programs
            .constants(unsafe { vm(cx) }.active_program)
            .to_vec(),
        // SAFETY: the lane run owns the VM, as for the global reads above.
        tables: Box::new(move |unit, fields, reads| {
            crate::compiled::FactTables::of(
                unsafe { vm(cx) },
                function,
                unit,
                fields,
                reads,
                &|_, _| None,
            )
        }),
    }
}
/// Whether the site's next compile is a b-jit region: the stencil tier's own loop, a demoted site (`LoopTier::demoted`),
/// or one not yet repaid at u-jit (`loop_model::base_region`); a site BaseJIT declined in the default mode compiles as a
/// u-jit region (`LoopTier::stencil_declined`).
pub(super) fn compiles_base(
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
pub(super) fn promotion_at(
    tiers: &quench_runtime::vm::tier_policy::Tiers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &LoopTier,
) -> Option<u64> {
    crate::compiled::loop_model::promotion_taken(tiers, site.span())
        .filter(|_| !region.stencil_only && !tier.demoted)
}
/// Whether a site whose b-jit region BaseJIT declined compiles again as a u-jit region: in the default mode, once
/// (`LoopTier::stencil_declined`, which it sets), where the loop is not the stencil tier's alone.
pub(super) fn recompiles_ultra(
    region: &crate::compiled::LoopRegion,
    tier: &mut LoopTier,
    [base, unstarted, admitted]: [bool; 3],
) -> bool {
    use crate::compiled::admission::{Tier, stencil_regions, tier_runs};
    let recompiles = base
        && unstarted
        && admitted
        && !region.stencil_only
        && !tier.stencil_declined
        && !stencil_regions()
        && tier_runs(&[Tier::Ultra]);
    tier.stencil_declined |= recompiles;
    recompiles
}
/// The number of taken edges at which the ultra region of `site` is due, read from the lane's VM.
fn ultra_region_due(cx: *mut LaneContext, site: &LoopSite) -> u64 {
    // SAFETY: the lane's VM is live, and nothing borrows it across the read.
    crate::compiled::loop_model::ultra_region_taken(unsafe { vm(cx) }.programs.tiers(), site.span())
}

/// Compiles the u-jit region of a site whose b-jit region BaseJIT declined, once it has run long enough to repay the
/// compile (`loop_model::ultra_region_taken`). One not repaid yet interprets on until it is (`LoopSite::interprets`),
/// and its next attempt compiles the u-jit region (`compiles_base`, the site being `stencil_declined`).
#[allow(clippy::type_complexity)]
pub(super) fn ultra_compile_when_due(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &mut LoopTier,
    (number_arrays, int_entries): (
        &[(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
        &[(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::IntRange,
        )],
    ),
    (typed_captures, int_captures): (&[u16], &[u16]),
) {
    let due = ultra_region_due(cx, site);
    if u64::from(site.taken.get()) >= due {
        return loop_compile_in_lane(
            cx,
            r,
            site,
            region,
            tier,
            number_arrays,
            int_entries,
            typed_captures,
            int_captures,
        );
    }
    site.needed.set(u32::try_from(due).unwrap_or(u32::MAX));
}
