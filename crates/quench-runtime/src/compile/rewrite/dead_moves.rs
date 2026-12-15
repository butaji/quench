use super::*;

/// The positions of the removable moves whose destination no later instruction reads: not a
/// protected position, nor a parameter's register.
pub(super) fn unread_move_positions(
    function: &BcFunction,
    analysis: &CodeLiveness,
    protected: &crate::bitset::BitSet,
    parameter_storage: RegisterSet,
    removable: &impl Fn(Instr) -> bool,
) -> Vec<usize> {
    let mut changed = Vec::new();
    for (pc, is_protected) in (0..function.code.len()).map(|pc| (pc, protected.contains(pc))) {
        let mov = function.code[pc];
        if !removable(mov) || is_protected {
            continue;
        }
        let destination = register_bit(mov.result_register());
        if destination & parameter_storage != 0
            || liveness::live_out(&analysis.successors, &analysis.live, pc) & destination != 0
        {
            continue;
        }
        changed.push(pc);
    }
    changed
}

/// Appends the non-NOP instructions of `old` to `code`, recording each one's new position in
/// `map` and carrying its live set along.
pub(super) fn keep_live_instructions(
    old: &[Instr],
    code: &mut Vec<Instr>,
    map: &mut [usize],
    live: &mut Option<Vec<RegisterSet>>,
) {
    for (pc, &instruction) in old.iter().enumerate() {
        map[pc] = code.len();
        if instruction.op() != NOP {
            if let Some(live) = live.as_mut() {
                live[code.len()] = live[pc];
            }
            code.push(instruction);
        }
    }
}

/// Overwrites the unread removable moves of `analysis` with `NOP`, returning their positions.
pub(super) fn nop_unread_moves(function: &mut BcFunction, analysis: &CodeLiveness) -> Vec<usize> {
    let protected = function_protected_positions(function);
    let parameter_storage = parameter_storage(function);
    let changed = unread_move_positions(
        function,
        analysis,
        &protected,
        parameter_storage,
        &removable,
    );
    for &pc in &changed {
        function.code[pc] = Instr::new(
            NOP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }
    changed
}
