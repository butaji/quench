//! Demanded bits, the backward half of the fact engine: what each value's readers observe of it. The forward solve
//! says what a value can be (`abstract_flow`); this says what must stay observable of it. Together they pick the
//! cheapest representation that is still exact: an int32 `+` or `-` whose every reader observes only its low 32 bits
//! (a bitwise operator, as in `(a + b) | 0`, or another such sum) is the wrapping int32 sum (`Overflow::Wrap`), held
//! in an integer register with no binary64 between it and its readers.
//!
//! Exactness: the exact sum of int32s is an integer far inside 2^53, so ToInt32 of it is its low 32 bits, and the low
//! 32 bits of a sum are the sum of its operands' low 32 bits. A chain of wrapping sums ending in a ToInt32 therefore
//! equals the exact computation's, and a value whose readers observe all of it never wraps.
use super::NumberOperation;
use crate::bytecode::unfold::read_registers;
use crate::bytecode::{ImmediateRole, Operand, Register, WideInstruction, for_each_instruction_successor};
use crate::vm::operations::NumberArithmetic;

/// What a value's readers observe of it, ordered by how much: a join is the larger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Demand {
    /// No reader.
    Unread,
    /// Only the low 32 bits (ToInt32 or ToUint32 of it).
    Low32,
    /// All of it.
    Whole,
}

/// The wrapping sums of one function's code and the reads that take their low 32 bits.
#[derive(Clone, Debug, Default)]
pub struct Wraps {
    /// Each pc's: whether its instruction is a wrapping int32 sum.
    pub wrapping: Vec<bool>,
    /// Each pc's registers it reads as a wrapping sum's int32 (every definition that reaches it wraps).
    pub low: Vec<Vec<bool>>,
}

impl Wraps {
    /// Whether the read of `register` at `pc` takes a wrapping sum's int32.
    pub fn reads_low(&self, pc: usize, register: Register) -> bool {
        self.low.get(pc).and_then(|low| low.get(usize::from(register))).copied().unwrap_or(false)
    }
}

/// The wrapping sums of `code` over `registers`: `operation(pc)` decodes an instruction's int32 Number operation,
/// `int32(pc, operand)` is the forward solve's proof that an operand holds an int32 before `pc`. A sum wraps where its
/// operands are int32s (proved, or wrapping sums' int32s) and its result's readers demand its low 32 bits alone.
pub fn wraps(
    code: &[WideInstruction],
    registers: usize,
    operation: impl Fn(usize) -> Option<NumberOperation>,
    int32: impl Fn(usize, Operand) -> bool,
) -> Wraps {
    let sums: Vec<Option<[Operand; 2]>> = (0..code.len()).map(|pc| sum(operation(pc))).collect();
    // The greatest set that justifies itself: every sum starts wrapping, and each round drops the sums whose operands
    // or readers the set no longer justifies. A chain (`(a + b + c) | 0`) wraps only as a whole, so a least fixpoint
    // from no sums would never find it. The set only shrinks, so the rounds end; where it settles, each sum in it has
    // int32 operands and low-32 readers given the set itself.
    let mut wrapping: Vec<bool> = (0..code.len()).map(|pc| sums[pc].is_some() && !code[pc].split_return().1).collect();
    loop {
        let found = Wraps { low: low_reads(code, registers, &wrapping), wrapping };
        let demand = demands(code, registers, &found.wrapping);
        let narrow = |pc: usize, operand: Operand| {
            int32(pc, operand) || operand.register_index().is_some_and(|register| found.reads_low(pc, register))
        };
        let next: Vec<bool> = (0..code.len())
            .map(|pc| {
                let (Some(operands), true) = (sums[pc], found.wrapping[pc]) else { return false };
                let result = code[pc].defined_register().map_or(Demand::Whole, |register| after(code, pc, &demand, register));
                result <= Demand::Low32 && operands.iter().all(|&operand| narrow(pc, operand))
            })
            .collect();
        if next == found.wrapping {
            return found;
        }
        wrapping = next;
    }
}

/// What the readers after `pc` demand of `register`, which the instruction at `pc` defines.
fn after(code: &[WideInstruction], pc: usize, demand: &[Vec<Demand>], register: Register) -> Demand {
    let mut joined = Demand::Unread;
    for_each_instruction_successor(pc, code[pc], |successor| {
        joined = joined.max(demand[successor][usize::from(register)]);
    });
    joined
}

/// The operands of `operation` where it is a Number `+` or `-` (an increment or decrement too).
fn sum(operation: Option<NumberOperation>) -> Option<[Operand; 2]> {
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

/// Whether `instruction` reads its operands only through ToInt32 (or ToUint32): a bitwise operator.
fn truncates(instruction: WideInstruction) -> bool {
    use super::numeric::binary_operation;
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        return false;
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let operation = binary_operation(instruction.binary_operator(), instruction.result_register(), left, right);
    matches!(operation, Some(NumberOperation::Bitwise(_)))
}

/// The registers `instruction` reads: a binary operator's operands, else what the renamer names
/// (`unfold::read_registers`); `Err` where it cannot name them, so every register is read whole.
fn reads(instruction: WideInstruction) -> Result<Vec<Register>, Vec<Register>> {
    if instruction.op().immediate_role() == ImmediateRole::BinaryOperator {
        let operands = [instruction.operand_b(), instruction.operand_c()];
        return Ok(operands.into_iter().filter_map(Operand::register_index).collect());
    }
    read_registers(instruction)
}

/// Each pc's demand of each register on entry: the join over the paths from it of what the first reader observes.
/// A bitwise operator demands its operands' low 32 bits, a wrapping sum passes its result's demand to its operands,
/// and any other reader demands all of a value.
fn demands(code: &[WideInstruction], registers: usize, wrapping: &[bool]) -> Vec<Vec<Demand>> {
    let mut demand = vec![vec![Demand::Unread; registers]; code.len() + 1];
    let mut changed = true;
    while changed {
        changed = false;
        for pc in (0..code.len()).rev() {
            let now = demand_before(code, pc, &demand, wrapping);
            if now != demand[pc] {
                demand[pc] = now;
                changed = true;
            }
        }
    }
    demand
}

/// The demand on entry to `pc`, from the demand after it (`demands`).
fn demand_before(code: &[WideInstruction], pc: usize, demand: &[Vec<Demand>], wrapping: &[bool]) -> Vec<Demand> {
    let instruction = code[pc];
    let registers = demand[pc].len();
    let mut now = vec![Demand::Unread; registers];
    for_each_instruction_successor(pc, instruction, |successor| {
        for (now, &after) in now.iter_mut().zip(demand.get(successor).into_iter().flatten()) {
            *now = (*now).max(after);
        }
    });
    let result = instruction.defined_register().map(|register| now[usize::from(register)]);
    if let Some(register) = instruction.defined_register() {
        now[usize::from(register)] = Demand::Unread;
    }
    let operand_demand = match (truncates(instruction), wrapping[pc]) {
        (true, _) => Demand::Low32,
        (false, true) => result.unwrap_or(Demand::Whole).max(Demand::Low32),
        (false, false) => Demand::Whole,
    };
    match reads(instruction) {
        Ok(read) => read.into_iter().for_each(|register| {
            let at = usize::from(register);
            now[at] = now[at].max(operand_demand);
        }),
        Err(_) => now.fill(Demand::Whole),
    }
    now
}

/// Each pc's registers every reaching definition of which is a wrapping sum, where the instruction at `pc` reads them
/// through ToInt32 (a bitwise operator or a wrapping sum): those reads take the int32 the sum keeps.
fn low_reads(code: &[WideInstruction], registers: usize, wrapping: &[bool]) -> Vec<Vec<bool>> {
    // Forward, a must-analysis: `Some(true)` where every definition reaching the pc wraps, `None` before any path.
    let mut wrapped: Vec<Option<Vec<bool>>> = vec![None; code.len() + 1];
    if !code.is_empty() {
        wrapped[0] = Some(vec![false; registers]);
    }
    let mut changed = true;
    while changed {
        changed = false;
        for pc in 0..code.len() {
            let Some(mut after) = wrapped[pc].clone() else { continue };
            if let Some(register) = code[pc].defined_register() {
                after[usize::from(register)] = wrapping[pc];
            }
            for_each_instruction_successor(pc, code[pc], |successor| {
                let joined = match &wrapped[successor] {
                    Some(old) => old.iter().zip(&after).map(|(&old, &new)| old && new).collect(),
                    None => after.clone(),
                };
                if wrapped[successor].as_ref() != Some(&joined) {
                    wrapped[successor] = Some(joined);
                    changed = true;
                }
            });
        }
    }
    (0..code.len())
        .map(|pc| match (&wrapped[pc], truncates(code[pc]) || wrapping[pc]) {
            (Some(wrapped), true) => wrapped.clone(),
            _ => vec![false; registers],
        })
        .collect()
}
