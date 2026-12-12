use super::*;

/// Lets a producer whose fallthrough successor returns its result return directly, including
/// when that `Return` is a jump target, the case `ReturnResult` cannot fuse; the `Return` stays
/// for its other predecessors. A `Return` on a handler or parameter-region boundary is left
/// alone: returning on its other side would cross the region. A binding site's resume PC only
/// projects the preceding call's lexical scope, so it does not block the flag. Run on every
/// function, so each producer that falls into a `Return` of its result carries the flag and
/// dispatch needs no look-ahead for terminal calls.
pub(in crate::compile) fn return_through_shared_returns(function: &mut BcFunction) {
    // Only a return's producer is decoded, and the region boundaries are found once one is.
    let mut boundaries = None;
    for pc in 1..function.code.len() {
        if function.instruction_at(pc).op() != RETURN {
            continue;
        }
        // The producer is the nearest instruction before the `Return` that is not a `Nop`.
        let Some(producer_pc) = (0..pc).rev().find(|&at| function.code[at].op() != NOP) else {
            continue;
        };
        let (producer, next) = (
            function.instruction_at(producer_pc),
            function.instruction_at(pc),
        );
        if !feeds_return(producer, next) {
            continue;
        }
        let boundaries = boundaries.get_or_insert_with(|| {
            region_boundaries(
                function.code.len(),
                &function.handlers,
                function.parameter_end_pc,
                &[],
            )
        });
        if (producer_pc + 1..=pc).any(|at| boundaries.contains(at)) {
            continue;
        }
        set_returns_from_frame(function, producer_pc);
    }
}

/// Whether `producer` is a result-carrying instruction without result flags that feeds `next`, a
/// `Return` of its result register.
pub(super) fn feeds_return(producer: WideInstruction, next: WideInstruction) -> bool {
    next.b() == crate::bytecode::RETURN_MODE_SINGLE
        && fuses(producer.op(), RETURN, |recipe| {
            matches!(recipe, Recipe::ReturnResult)
        })
        && producer.result_flags() == 0
        && producer.result_register() == next.register_a()
}

/// Marks the instruction at `pc` (narrow or wide) as returning from its frame.
pub(super) fn set_returns_from_frame(function: &mut BcFunction, pc: usize) {
    let packed = &mut function.code[pc];
    if packed.is_wide() {
        crate::bytecode::wide_entry_mut(&mut function.wide, *packed).set_returns_from_frame();
    } else {
        packed.set_returns_from_frame();
    }
}

/// Spells a strict function's property sets as their strict ops, so the op alone carries the
/// set's strictness and dispatch need not consult the function.
pub(in crate::compile) fn express_strict_sets(function: &mut BcFunction) {
    if !function.strict {
        return;
    }
    let strict_op = |op: Op| STRICT_VARIANTS[op as usize];
    for packed in &mut function.code {
        if packed.is_wide() {
            let wide = crate::bytecode::wide_entry_mut(&mut function.wide, *packed);
            if let Some(op) = strict_op(wide.op()) {
                wide.set_op(op);
            }
        } else if let Some(op) = strict_op(packed.op()) {
            packed.set_op(op);
        }
    }
}
