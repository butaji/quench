use super::*;

/// The first pc after `pc` whose instruction is not a `Nop`: the instruction control reaches
/// next, since a `Nop` falls through. `None` past the end.
pub(in crate::compile) fn next_live(code: &[Instr], pc: usize) -> Option<usize> {
    (pc + 1..code.len()).find(|&next| code[next].op() != NOP)
}

/// How many of `code`'s instructions are not `Nop`s: the count the code would have compacted.
pub(in crate::compile) fn live_count(code: &[Instr]) -> usize {
    code.iter()
        .filter(|instruction| instruction.op() != NOP)
        .count()
}

