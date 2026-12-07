use super::*;

/// A register live across the instruction at `pc`, not defined by it, carries its value on: its
/// node joins each successor's node for it.
pub(super) fn carry_live_registers(
    classes: &mut Classes,
    defined: &[Option<u32>],
    live_in: &[Vec<Option<u32>>],
    live: &[RegisterSet],
    successors: &Successors,
    pc: usize,
    registers: usize,
) {
    for register in live[pc]
        .members()
        .take_while(|&register| register < registers)
    {
        if defined[register].is_some() {
            continue;
        }
        let Some(here) = live_in[pc][register] else {
            continue;
        };
        for (successor, _) in successors.at(pc) {
            if let Some(Some(next)) = live_in.get(successor).map(|row| row[register]) {
                classes.union(here, next);
            }
        }
    }
}
