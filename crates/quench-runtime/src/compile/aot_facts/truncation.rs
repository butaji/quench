//! Truncated uses: an integer `+`, `-` or `*` whose every use applies ToInt32 to its value (a bitwise
//! operator, `(a + b) | 0`), or is itself such an operation, needs only its value modulo 2^32. Where the
//! exact value is a binary64 (an integer of at most 2^53, which the tier proves of its operands' ranges),
//! that residue is the wrapping int32 operation's, so the staged Number row computes it as
//! `Overflow::Wrap` with no overflow test (V8's word32 truncation). A fact of the code alone, read by
//! every tier that lowers it, over whatever instructions it lowers (its own or with calls unfolded).

use crate::bitset::BitSet;
use crate::bytecode::{
    ConstructArguments, FieldBase, FieldLayout, ImmediateLayout, InstructionField, Operand,
    Register, RegisterWindow, WideInstruction, for_each_instruction_successor,
};
use crate::staged::numeric::ArithmeticOperation;
use crate::staged::{NumberOperation, Operation};

/// At each immediate ToInt32 use, the sum it alone consumes. Two int32s add or
/// subtract exactly in binary64. Their low word therefore suffices for this use.
/// A join can also receive another definition, and a handler can observe the full sum.
pub fn truncated_sums(
    code: &[WideInstruction],
    leaders: &BitSet,
    int32: impl Fn(usize, Operand) -> bool,
) -> Vec<Option<Register>> {
    let mut sums = vec![None; code.len() + 1];
    for (pc, &[sum, reader]) in code.array_windows().enumerate() {
        if leaders.contains(pc + 1) || sum.result_flags() != 0 || !truncates(reader) {
            continue;
        }
        let Some(register) = sum.defined_register() else {
            continue;
        };
        if !may_read(reader, register) || !exact_sum(sum, |operand| int32(pc, operand)) {
            continue;
        }
        if reader.defined_register() == Some(register) || uses(code, pc) == [pc + 1] {
            sums[pc + 1] = Some(register);
        }
    }
    sums
}

fn exact_sum(instruction: WideInstruction, int32: impl Fn(Operand) -> bool) -> bool {
    match Operation::number_of(instruction) {
        Some(NumberOperation::Arithmetic(sum)) if sum.operation.additive() => {
            int32(sum.left) && int32(sum.right)
        }
        Some(NumberOperation::IncDec(step)) => int32(Operand::register(step.source)),
        _ => false,
    }
}

/// The instructions of `code` that are an integer `+`, `-` or `*` (`Binary`) whose every use truncates.
pub fn truncated(code: &[WideInstruction]) -> BitSet {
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
        for (pc, pc_uses) in uses.iter().enumerate() {
            if truncated.contains(pc)
                && !pc_uses
                    .iter()
                    .all(|at| truncates(code[*at]) || truncated.contains(*at))
            {
                truncated.remove(pc);
                changed = true;
            }
        }
        if !changed {
            return truncated;
        }
    }
}

/// Whether `instruction` is a plain `+`, `-` or `*` of two operands, whatever opcode denotes it (`Operation::number_of`).
fn integral(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && matches!(
            Operation::<u64, ()>::number_of(instruction),
            Some(NumberOperation::Arithmetic(ArithmeticOperation { operation, .. }))
                if operation.integral()
        )
}

/// Whether `instruction` applies ToInt32 (or ToUint32, equal modulo 2^32) to each operand it reads: a bitwise operator,
/// whatever completes its result (`return (a + b) | 0` is the bitwise record with its return flag).
fn truncates(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<u64, ()>::decode_completed(instruction, crate::staged::DecodeContext::EMPTY),
        Some((
            Operation::Number(NumberOperation::Bitwise(
                crate::staged::numeric::BitwiseOperation {
                    mode: crate::staged::numeric::ArithmeticMode::Canonical,
                    ..
                }
            )),
            _
        ))
    )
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
        if may_read(instruction, register) {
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

/// Whether `instruction` may read `register`: in a register or operand field, its result register where it reads it,
/// a field read's base, a window it passes (a field pair's, a call immediate's or a construction's), a register pair or
/// a construction's spread list; and any register where its reads are a
/// method site's or a superinstruction's, which the code alone does not tell.
pub fn may_read(instruction: WideInstruction, register: Register) -> bool {
    let op = instruction.op();
    crate::bytecode::used_registers(instruction).contains(&register)
        || (op.result_layout().reads_result_register() && instruction.result_register() == register)
        || field_layout_reads(instruction, register)
        || immediate_reads(instruction, register)
}

/// Whether a window, a field read's base or a construction's arguments named by a field of `instruction` hold
/// `register`.
fn field_layout_reads(instruction: WideInstruction, register: Register) -> bool {
    let has = |layout: FieldLayout| {
        InstructionField::ALL
            .iter()
            .any(|field| instruction.op().field_layout(*field) == layout)
    };
    (has(FieldLayout::RegisterWindowBase) && holds(instruction.register_window(), register))
        || (instruction.op().field_layout(InstructionField::B) == FieldLayout::FieldBase
            && FieldBase(instruction.b()).register_index() == Some(register))
        || (has(FieldLayout::ConstructArguments)
            && match instruction.construct_arguments() {
                ConstructArguments::Registers(window) => holds(window, register),
                ConstructArguments::Array(list) => list == register,
            })
}

/// Whether the immediate of `instruction` names `register`: a call window or a register pair holds it, or its reads are
/// a method site's or a superinstruction's, which the code alone does not tell.
fn immediate_reads(instruction: WideInstruction, register: Register) -> bool {
    let op = instruction.op();
    let named = match op.immediate_layout() {
        ImmediateLayout::CallWindow
        | ImmediateLayout::CallWindowWithEvalFlags
        | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags => {
            holds(instruction.call_window(), register)
        }
        ImmediateLayout::RegisterPair => {
            let (first, second) = instruction.register_pair();
            first == register || second == register
        }
        _ => false,
    };
    named || op.immediate_role().indexes_reads()
}

fn holds(window: RegisterWindow, register: Register) -> bool {
    (window.base..window.base.saturating_add(window.count)).contains(&register)
}
