//! The passes `compile::lower_settled` runs over a function, in its order: the numeric pass, the
//! plain-slot promotion, the specialized promotions, and the live sets of the final code.

use super::*;

/// The plain-slot proof of the function, after its promotion: the words the final code keeps.
/// The frame slots that are not plain locals (`drop_unread_self_binding`) and the promotions
/// rewrite only operations, so they leave the proof as it is.
pub(super) fn promote_plain_slots<'a>(
    function: &mut BcFunction,
    tables: &LoweringTables<'_>,
    atom_name: &impl Fn(usize) -> Option<&'a str>,
    scratch: &mut CompileScratch,
) -> crate::heap::ThinBoxSlice<u64> {
    // Renaming a plain slot's operations keeps it plain (validation re-derives the same
    // proof from the specialized code), so frame registers start from the same slots.
    frame_registers::drop_unread_self_binding(function, tables.superinstructions, atom_name);
    // Specialization renames operations without moving control, so the TDZ analyses of both
    // passes read one set of blocks.
    let flow = crate::bytecode::initialization::FlowCell::new();
    let plain_slots =
        Compiler::specialize_plain_local_operations(function, tables.superinstructions, &flow);
    frame_registers::promote(
        function,
        plain_slots.clone(),
        tables.superinstructions,
        tables.undefined_constant,
        atom_name,
        &flow,
        scratch,
    );
    // The proof above is the final code's `plain_local_slots`: the passes after `promote` move no
    // slot, and `numeric::apply_plain_local_stores` fuses a plain store into its producer, which
    // the dataflow reads as the same initializing write (`initialization::accesses`). So the
    // runtime's first read need not derive the set again (`Function::plain_locals`).
    plain_slots.words().to_vec().into()
}

/// The reads the final code rewrites, then the live sets of the final code.
pub(super) fn final_rewrites_and_solve<'a>(
    function: &mut BcFunction,
    tables: &LoweringTables<'_>,
    atom_name: &impl Fn(usize) -> Option<&'a str>,
    scratch: &mut CompileScratch,
) -> Option<Vec<liveness::RegisterSet>> {
    rest_reads::rewrite(
        function,
        tables.methods,
        tables.field_sites,
        tables.superinstructions,
        &|atom| atom_name(atom as usize) == Some("length"),
    );
    solve_final_code(function, tables, scratch)
}

/// The numeric pass over a numeric function, with the liveness it reads.
pub(super) fn lower_numeric(
    function: &mut BcFunction,
    tables: &LoweringTables<'_>,
    scratch: &mut CompileScratch,
) {
    let live = liveness::buffers::analyze_with(
        function,
        tables.methods,
        tables.field_sites,
        tables.superinstructions,
        &mut scratch.liveness,
    );
    numeric::apply(function, live.as_deref());
}

/// The promotions of a specialized function's objects and loop constants.
pub(super) fn promote_specialized(
    function: &mut BcFunction,
    tables: &LoweringTables<'_>,
    scratch: &mut CompileScratch,
) {
    if coalescing_repays(function) {
        rewrite::coalesce_promoted_moves(
            function,
            tables.methods,
            tables.field_sites,
            tables.superinstructions,
            scratch,
        );
    }
    object_registers::promote(
        function,
        tables.methods,
        tables.field_sites,
        tables.superinstructions,
        tables.object_sites,
        scratch,
    );
    rewrite::hoist_loop_constants(
        function,
        tables.methods,
        tables.field_sites,
        tables.superinstructions,
        scratch,
    );
}

/// The live sets of the final code, when it still has plain local stores to fuse.
fn solve_final_code(
    function: &mut BcFunction,
    tables: &LoweringTables<'_>,
    scratch: &mut CompileScratch,
) -> Option<Vec<liveness::RegisterSet>> {
    let mut solved = None;
    if function
        .code
        .iter()
        .any(|instruction| instruction.op().traits().has(Traits::PLAIN_LOCAL_STORE))
    {
        // This solve stays even when the first one ran: the passes above rewrite the code it
        // reads (`drop_unread_self_binding`, the promotions, `hoist_loop_constants`, `rest_reads`),
        // and none of them reports whether it changed anything, so the first solve's sets are
        // not known to match it.
        let live = liveness::buffers::analyze_with(
            function,
            tables.methods,
            tables.field_sites,
            tables.superinstructions,
            &mut scratch.liveness,
        );
        if !numeric::apply_plain_local_stores(function, live.as_deref()) {
            solved = live;
        }
    }
    solved
}

/// The largest loop-free body whose copies are coalesced. This bound is unmeasured: the copy
/// scans visit at most `copies::SCAN_LIMIT` instructions per `Move`, and the liveness and copy
/// buffers are reused from `CompileScratch`, so a loop-free body's coalescing grows with its
/// size rather than with its block lengths. The bound was picked without a measurement and
/// must be checked on octane-code-load, where a coalescing pass once cost 4.7% of the run.
/// It covers a leaf small enough for a call entry to recognise by its shape
/// (`capture_append::recognizes`), which is 16 instructions or fewer.
const LOOP_FREE_COALESCE_INSTRUCTIONS: usize = 128;

/// Whether coalescing the copies frame-register promotion left repays its cost: a body that
/// loops runs its instructions many times and its loops' tiers read the coalesced shape, and a
/// loop-free body up to `LOOP_FREE_COALESCE_INSTRUCTIONS` is coalesced too, since its scans are
/// bounded (see that constant).
fn coalescing_repays(function: &BcFunction) -> bool {
    rewrite::live_count(&function.code) <= LOOP_FREE_COALESCE_INSTRUCTIONS || function.loops()
}
