use super::*;

/// Coalesces the copies frame-register promotion leaves: each promoted load or store of a
/// local becomes a `Move` beside the instruction that produces or consumes its value. The
/// same producer and consumer coalescing as `apply` folds them away, one round of each, as
/// `apply` makes its own: later rounds' code saved less run time than their compile cost.
pub(in crate::compile) fn coalesce_promoted_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    scratch: &mut CompileScratch,
) {
    // The `Nop`s the passes leave in place are dropped by the one compaction `lower_settled` ends with.
    let mut liveness = None;
    coalesce_distant_producer_moves(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut liveness,
        scratch,
    );
    remove_superseded_moves(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut liveness,
        scratch,
    );
    if let Some(facts) = liveness {
        facts.recycle(scratch);
    }
}

/// The copy forwarding and dead-move removal that follow the producer coalescing, sharing its liveness.
pub(super) fn remove_superseded_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    liveness: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) {
    forward_move_sources(
        function,
        methods,
        field_sites,
        superinstructions,
        liveness,
        scratch,
    );
    remove_dead_moves(
        function,
        methods,
        field_sites,
        superinstructions,
        liveness,
        scratch,
    );
}

/// Removes each `Move` or `LoadConst` whose destination no path reads before writing it again:
/// the copy into a temporary or a promoted local that coalescing left behind once its readers
/// moved to the source, or the `undefined` a promoted local was opened with before its first
/// real write. Both are pure and write only their result, so a dead one is unobservable. A
/// parameter's register is kept, as legacy `f.arguments` reflection reads it.
pub(super) fn remove_dead_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    let Some(analysis) = removal_analysis(
        function,
        methods,
        field_sites,
        superinstructions,
        current,
        scratch,
    ) else {
        return false;
    };
    let changed = nop_unread_moves(function, &analysis);
    hand_on(
        analysis,
        &changed,
        function,
        methods,
        field_sites,
        superinstructions,
        current,
    )
}

/// Whether `i` is a pure instruction a dead move may be: removable when its result is unread.
pub(super) fn removable(i: Instr) -> bool {
    i.op().traits().has(Traits::REMOVABLE_WHEN_DEAD) && !i.is_wide() && i.result_flags() == 0
}

/// The liveness a removal pass reads, or `None` when `function` has no removable instruction.
pub(super) fn removal_analysis(
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> Option<CodeLiveness> {
    if !function
        .code
        .iter()
        .any(|&instruction| removable(instruction))
    {
        return None;
    }
    CodeLiveness::of(
        current,
        function,
        methods,
        field_sites,
        superinstructions,
        scratch,
    )
}

/// Hands `analysis` on to the next pass after the instructions at `changed` were rewritten in
/// place, and whether any was.
pub(super) fn hand_on(
    analysis: CodeLiveness,
    changed: &[usize],
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
) -> bool {
    *current = Some(if changed.is_empty() {
        CodeFacts::Live(analysis)
    } else {
        analysis.rewritten(changed, function, methods, field_sites, superinstructions)
    });
    !changed.is_empty()
}

/// Drops every `Nop`, relocating jumps, handlers and source positions onto the instruction
/// that followed it. The per-pc live sets, when given, are compacted with the same map: a `Nop`
/// passes its successor's live set through, so a dropped entry loses nothing.
pub(in crate::compile) fn remove_nops(
    function: &mut BcFunction,
    live: &mut Option<Vec<RegisterSet>>,
    scratch: &mut CompileScratch,
) {
    if !function
        .code
        .iter()
        .any(|instruction| instruction.op() == NOP)
    {
        return;
    }
    let old = std::mem::take(&mut function.code);
    let mut code = scratch.code_buffer(old.len());
    let map = scratch.remap(old.len());
    keep_live_instructions(&old, &mut code, map, live);
    map[old.len()] = code.len();
    if let Some(live) = live.as_mut() {
        live[code.len()] = live[old.len()];
        live.truncate(code.len() + 1);
    }
    relocate(
        &mut code,
        &mut function.wide,
        &*map,
        &mut function.handlers,
        &mut function.parameter_end_pc,
        &mut function.binding_sites,
        &mut function.source_positions,
        &old,
    );
    function.code = code;
    scratch.recycle_code(old);
}
