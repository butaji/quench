use super::*;

/// Retargets a producer to the destination of a later `Move` of its result, the
/// non-adjacent form of `ProducerMove`: `src = producer; ...; dst = Move src` becomes
/// `dst = producer; ...; Nop`. Call arguments are evaluated before their window is
/// reserved, so each argument computed ahead of another argument's evaluation ends in such
/// a move. Writing `dst` earlier is unobservable when the span between the two is one basic
/// block that neither reads nor writes `dst` or `src`, the handlers covering the producer read
/// neither register (`CodeLiveness::handler_live`; the span lies under one set of handlers,
/// since its boundaries are protected positions), `src` is dead after the move, and neither
/// register is promoted local storage (which legacy `f.arguments` reflection reads). Each
/// coalesced span updates the transfer masks and live sets it changes before the next move is
/// read (`CodeLiveness::coalesce`), so spans may nest and chain within one pass.
pub(super) fn coalesce_distant_producer_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    // Liveness is the expensive part; a function without a `Move` has nothing to coalesce.
    if !function
        .code
        .iter()
        .any(|instruction| instruction.op() == MOVE)
    {
        return false;
    }
    let Some(mut analysis) = CodeLiveness::of(
        current,
        function,
        methods,
        field_sites,
        superinstructions,
        scratch,
    ) else {
        return false;
    };
    let protected = protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    );
    let storage = function
        .local_registers
        .iter()
        .fold(RegisterSet::default(), |mask, entry| {
            mask | register_bit(entry.register)
        });
    let mut changed = Vec::new();
    // A move of a register onto itself may have kept the register live upstream, so after
    // one is dropped the live sets are derived anew and no span is coalesced on stale ones.
    let mut live_exact = true;
    for target in 0..function.code.len() {
        let mov = function.code[target];
        if mov.op() != MOVE || mov.is_wide() || protected.contains(target) {
            continue;
        }
        let (source, destination) = (mov.register_b(), mov.result_register());
        let pair = register_bit(source) | register_bit(destination);
        if source == destination {
            function.code[target] = Instr::new(NOP, 0, 0, 0, 0);
            changed.push(target);
            live_exact = false;
            continue;
        }
        if !live_exact
            || pair.count_ones() != 2
            || pair & storage != 0
            || liveness::live_out(&analysis.successors, &analysis.live, target)
                & register_bit(source)
                != 0
        {
            continue;
        }
        let Some(producer) =
            block_producer(function, &protected, &analysis.transfers, target, pair)
        else {
            continue;
        };
        let instruction = function.code[producer];
        if instruction.is_wide()
            || analysis.handler_live(producer) & pair != 0
            || !coalesces_at_a_distance(instruction.op())
            || instruction.result_register() != source
            || analysis.transfers[producer].1 != register_bit(source)
            || analysis.transfers[producer].0 & pair != 0
        {
            continue;
        }
        let mut retargeted = instruction;
        retargeted.set_result_register(destination);
        function.code[producer] = retargeted;
        function.code[target] = Instr::new(NOP, 0, 0, 0, 0);
        changed.extend([producer, target]);
        let span = CoalescedSpan {
            producer,
            target,
            source: register_bit(source),
            destination_out: register_bit(destination) & analysis.live[target + 1],
        };
        analysis.coalesce(&span, function, methods, field_sites, superinstructions);
    }
    if live_exact {
        debug_assert!(
            liveness::analyze_transfers(function, &analysis.transfers) == analysis.live,
            "coalesced liveness matches the code"
        );
        *current = Some(CodeFacts::Live(analysis));
        return !changed.is_empty();
    }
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
