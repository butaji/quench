//! Wrapping int32 sums: an int32 `+` or `-` whose one reader is the next instruction's ToInt32 (a bitwise operator, as
//! in `(a + b) | 0`) is the wrapping int32 sum. The exact sum of two int32s lies within 2^32, where binary64 holds it
//! exactly, so its ToInt32 is its low 32 bits: the sum's register holds that int32 (`Overflow::Wrap`) for its reader,
//! with no binary64 between them.
use quench_runtime::bytecode::unfold::read_registers;
use quench_runtime::bytecode::{ImmediateRole, Operand, Register, WideInstruction, for_each_instruction_successor};
use quench_runtime::staged::NumberOperation;
use quench_runtime::staged::numeric::binary_operation;
use quench_runtime::vm::operations::NumberArithmetic;

/// Each pc's wrapped register: the int32 sum the instruction before defined for this one, its one reader. `sums(pc)`
/// is whether the instruction at `pc` is a Number `+` or `-` (`sum`) of operands the solve proves int32.
pub(super) fn wraps(
    code: &[WideInstruction],
    (registers, leaders): (usize, &[bool]),
    sums: impl Fn(usize) -> bool,
) -> Vec<Option<Register>> {
    let live = live(code, registers);
    let mut wrapped = vec![None; code.len() + 1];
    for pc in 1..code.len() {
        let (sum, reader) = (code[pc - 1], code[pc]);
        let Some(register) = sum.defined_register() else {
            continue;
        };
        let reads = [reader.operand_b(), reader.operand_c()].contains(&Operand::register(register));
        let mut after = false;
        for_each_instruction_successor(pc, reader, |successor| {
            after |= live.get(successor).is_some_and(|live| live[usize::from(register)]);
        });
        let dead = !after || reader.defined_register() == Some(register);
        if !leaders[pc] && !sum.split_return().1 && truncates(reader) && reads && dead && sums(pc - 1) {
            wrapped[pc] = Some(register);
        }
    }
    wrapped
}

/// The operands of `operation` where it is a Number `+` or `-` (an increment or decrement too).
pub(super) fn sum(operation: Option<NumberOperation>) -> Option<[Operand; 2]> {
    match operation? {
        NumberOperation::Arithmetic(arithmetic)
            if matches!(arithmetic.operation, NumberArithmetic::Add | NumberArithmetic::Subtract) =>
        {
            Some([arithmetic.left, arithmetic.right])
        }
        NumberOperation::IncDec(step) => Some([Operand::register(step.source); 2]),
        _ => None,
    }
}

/// Whether `instruction` reads its operands only through ToInt32 (or ToUint32, the same low 32 bits): a bitwise
/// operator.
fn truncates(instruction: WideInstruction) -> bool {
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        return false;
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let operation = binary_operation(instruction.binary_operator(), instruction.result_register(), left, right);
    matches!(operation, Some(NumberOperation::Bitwise(_)))
}

/// The registers live into each pc: read on some path from it before any write. An instruction whose reads the
/// renamer cannot name reads every register.
fn live(code: &[WideInstruction], registers: usize) -> Vec<Vec<bool>> {
    let mut live = vec![vec![false; registers]; code.len() + 1];
    let mut changed = true;
    while changed {
        changed = false;
        for pc in (0..code.len()).rev() {
            let instruction = code[pc];
            let mut now = vec![false; registers];
            for_each_instruction_successor(pc, instruction, |successor| {
                for (now, &after) in now.iter_mut().zip(live.get(successor).into_iter().flatten()) {
                    *now |= after;
                }
            });
            if let Some(defined) = instruction.defined_register() {
                now[usize::from(defined)] = false;
            }
            if instruction.split_return().1 {
                now[usize::from(instruction.result_register())] = true;
            }
            match reads(instruction) {
                Ok(read) => read.into_iter().for_each(|register| now[usize::from(register)] = true),
                Err(_) => now.fill(true),
            }
            if now != live[pc] {
                live[pc] = now;
                changed = true;
            }
        }
    }
    live
}

/// The registers `instruction` reads: a binary operator's operands, else what the renamer names
/// (`unfold::read_registers`), which refuses a returning operator.
fn reads(instruction: WideInstruction) -> Result<Vec<Register>, Vec<Register>> {
    if instruction.op().immediate_role() == ImmediateRole::BinaryOperator {
        let operands = [instruction.operand_b(), instruction.operand_c()];
        return Ok(operands.into_iter().filter_map(Operand::register_index).collect());
    }
    read_registers(instruction)
}
