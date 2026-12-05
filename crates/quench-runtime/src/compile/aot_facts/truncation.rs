//! Truncated uses: an integer `+`, `-` or `*` whose every use applies ToInt32 to its value (a bitwise
//! operator, `(a + b) | 0`), or is itself such an operation, needs only its value modulo 2^32. Where the
//! exact value is a binary64 (an integer of at most 2^53, which the tier proves of its operands' ranges),
//! that residue is the wrapping int32 operation's, so the staged Number row computes it as
//! `Overflow::Wrap` with no overflow test (V8's word32 truncation). A fact of the code alone, read by
//! every tier that lowers it, over whatever instructions it lowers (its own or with calls unfolded).

use crate::bitset::BitSet;
use crate::bytecode::{Op, WideInstruction, for_each_instruction_successor};
use crate::vm::operations::{NumberArithmetic, NumberBitwise};

/// Per instruction of `code`, whether it is an integer `+`, `-` or `*` (`Binary`) whose every use truncates.
pub fn truncated(code: &[WideInstruction]) -> Vec<bool> {
    let mut truncated = BitSet::from_fn(code.len(), |pc| integral(code[pc]));
    let uses: Vec<Vec<usize>> = (0..code.len())
        .map(|pc| {
            if truncated.contains(pc) {
                uses(code, pc)
            } else {
                Vec::new()
            }
        })
        .collect();
    loop {
        let mut changed = false;
        for pc in 0..code.len() {
            if truncated.contains(pc)
                && !uses[pc]
                    .iter()
                    .all(|at| truncates(code[*at]) || truncated.contains(*at))
            {
                truncated.remove(pc);
                changed = true;
            }
        }
        if !changed {
            return (0..code.len()).map(|pc| truncated.contains(pc)).collect();
        }
    }
}

/// Whether `instruction` is a plain `+`, `-` or `*` of two operands.
fn integral(instruction: WideInstruction) -> bool {
    instruction.op() == Op::Binary
        && instruction.result_flags() == 0
        && NumberArithmetic::from_operator(instruction.binary_operator())
            .is_some_and(|operation| operation != NumberArithmetic::Divide)
}

/// Whether `instruction` applies ToInt32 (or ToUint32, equal modulo 2^32) to each operand it reads: a bitwise operator.
fn truncates(instruction: WideInstruction) -> bool {
    instruction.op() == Op::Binary
        && NumberBitwise::from_operator(instruction.binary_operator()).is_some()
}

/// The instructions that read the value the instruction at `pc` defines: every reader on a path from it
/// before the register is written again.
fn uses(code: &[WideInstruction], pc: usize) -> Vec<usize> {
    let register = code[pc].result_register();
    let (mut seen, mut work, mut found) = (BitSet::new(code.len()), Vec::new(), Vec::new());
    for_each_instruction_successor(pc, code[pc], |next| work.push(next));
    while let Some(at) = work.pop() {
        if at >= code.len() || !seen.insert(at) {
            continue;
        }
        let instruction = code[at];
        if crate::bytecode::used_registers(instruction).contains(&register) {
            found.push(at);
        }
        if instruction
            .written_registers()
            .any(|written| written == register)
        {
            continue;
        }
        for_each_instruction_successor(at, instruction, |next| work.push(next));
    }
    found
}
