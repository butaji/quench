use super::*;

const MOVE_REGISTERS: u32 = 2;

/// Retargets a producer to the destination of a later `Move` of its result, the
/// non-adjacent form of `ProducerMove`: `src = producer; ...; dst = Move src` becomes
/// `dst = producer; ...; Nop`. Call arguments are evaluated before their window is
/// reserved, so each argument computed ahead of another argument's evaluation ends in such
pub(super) fn coalesce_distant_producer_moves(
    cx: &mut RewriteCx<'_, '_, impl liveness::MethodArguments + ?Sized>,
) -> bool {
    // Liveness is the expensive part; a function without a `Move` has nothing to coalesce.
    let Some(mut analysis) = candidate_analysis(cx, |instruction| instruction.op() == MOVE) else {
        return false;
    };
    let (changed, live_exact) = coalesce_moves(cx, &mut analysis);
    finish_coalescing(analysis, &changed, live_exact, cx)
}

/// Coalesces the moves of `analysis`'s code in code order: the pcs changed, and whether the live
/// sets stay exact.
fn coalesce_moves(
    cx: &mut RewriteCx<'_, '_, impl liveness::MethodArguments + ?Sized>,
    analysis: &mut CodeLiveness,
) -> (Vec<usize>, bool) {
    let protected = cx.function.protected_positions();
    let storage = parameter_storage(cx.function);
    let mut changed = Vec::new();
    let mut live_exact = true;
    for target in 0..cx.function.code.len() {
        let mov = cx.function.code[target];
        if mov.op() != MOVE || mov.is_wide() || protected.contains(target) {
            continue;
        }
        if mov.register_b() == mov.result_register() {
            drop_self_move(cx.function, target, &mut changed);
            live_exact = false;
            continue;
        }
        if live_exact
            && let Some(producer) = coalesce_move(
                cx,
                analysis,
                &protected,
                storage,
                target,
            )
        {
            changed.extend([producer, target]);
        }
    }
    (changed, live_exact)
}

/// Drops the `Move` at `target`, which copies a register onto itself. A move of a register onto
/// itself may have kept the register live upstream, so after one is dropped the live sets are
/// derived anew and no span is coalesced on stale ones.
fn drop_self_move(function: &mut BcFunction, target: usize, changed: &mut Vec<usize>) {
    function.code[target] = Instr::new(
        NOP,
        0,
        0,
        0,
        0,
    );
    changed.push(target);
}

/// The coalescing's last step: with exact live sets the code's liveness is kept, otherwise the
/// changed pcs are handed on.
fn finish_coalescing(
    analysis: CodeLiveness,
    changed: &[usize],
    live_exact: bool,
    cx: &mut RewriteCx<'_, '_, impl liveness::MethodArguments + ?Sized>,
) -> bool {
    if live_exact {
        debug_assert!(
            liveness::analyze_successors(cx.function, &analysis.transfers, &analysis.successors)
                == analysis.live,
            "coalesced liveness matches the code"
        );
        cx.current = Some(CodeFacts::Live(analysis));
        return !changed.is_empty();
    }
    hand_on(analysis, changed, cx)
}

/// The parameters' promoted storage, which legacy `f.arguments` reflection reads; no other
/// promoted local is observable between a producer and its move.
pub(super) fn parameter_storage(function: &BcFunction) -> RegisterSet {
    function
        .local_registers
        .iter()
        .filter(|entry| entry.local < function.params)
        .fold(RegisterSet::default(), |mask, entry| {
            mask | register_bit(entry.register)
        })
}

/// Retargets the producer of the `Move` at `target` to its destination and drops the move, where
/// the distant producer rule allows it. Returns the producer's pc.
/// a move. Writing `dst` earlier is unobservable when the span between the two is one basic
/// block that neither reads nor writes `dst` or `src`, the handlers covering the producer read
/// neither register (`CodeLiveness::handler_live`; the span lies under one set of handlers,
/// since its boundaries are protected positions), `src` is dead after the move, and neither
/// register is a parameter's promoted storage (which legacy `f.arguments` reflection reads). Each
/// coalesced span updates the transfer masks and live sets it changes before the next move is
/// read (`CodeLiveness::coalesce`), so spans may nest and chain within one pass.
fn coalesce_move(
    cx: &mut RewriteCx<'_, '_, impl liveness::MethodArguments + ?Sized>,
    analysis: &mut CodeLiveness,
    protected: &crate::bitset::BitSet,
    storage: RegisterSet,
    target: usize,
) -> Option<usize> {
    let mov = cx.function.code[target];
    let (source, destination) = (mov.register_b(), mov.result_register());
    let producer = distant_producer(cx.function, protected, analysis, storage, target)?;
    let mut retargeted = cx.function.code[producer];
    retargeted.set_result_register(destination);
    cx.function.code[producer] = retargeted;
    cx.function.code[target] = Instr::new(
        NOP,
        0,
        0,
        0,
        0,
    );
    let span = CoalescedSpan {
        producer,
        target,
        source: register_bit(source),
        destination_out: register_bit(destination) & analysis.live[target + 1],
    };
    analysis.coalesce(&span, cx);
    Some(producer)
}

/// The producer of the `Move` at `target`, where it may write the move's destination directly: the
/// move's registers are a pair of plain, unpromoted registers that the move leaves live nowhere
/// else, and the producer's result is the move's source alone.
fn distant_producer(
    function: &BcFunction,
    protected: &crate::bitset::BitSet,
    analysis: &CodeLiveness,
    storage: RegisterSet,
    target: usize,
) -> Option<usize> {
    let mov = function.code[target];
    let (source, destination) = (mov.register_b(), mov.result_register());
    let pair = register_bit(source) | register_bit(destination);
    if pair.count_ones() != MOVE_REGISTERS
        || pair & storage != 0
        || liveness::live_out(&analysis.successors, &analysis.live, target) & register_bit(source)
            != 0
    {
        return None;
    }
    let producer = block_producer(function, protected, &analysis.transfers, target, pair)?;
    let instruction = function.code[producer];
    if instruction.is_wide()
        || analysis.handler_live(producer) & pair != 0
        || !coalesces_at_a_distance(instruction.op())
        || instruction.result_register() != source
        || analysis.transfers[producer].1 != register_bit(source)
        || analysis.transfers[producer].0 & pair != 0
    {
        return None;
    }
    // A call can publish its argument and return it through another
    // object. Keep the allocation's local as a witness when the copy
    // would move it across a call into a reusable argument register.
    if instruction.op().traits().has(Traits::ALLOCATES)
        && function.code.get(target + 1).is_some_and(|next| {
            next.op().control_flow_layout() == ControlFlowLayout::Call
                && analysis.transfers[target + 1].0 & register_bit(destination) != 0
        })
        && function.code[producer + 1..target]
            .iter()
            .any(|ins| ins.op().control_flow_layout() == ControlFlowLayout::Call)
    {
        return None;
    }
    Some(producer)
}
