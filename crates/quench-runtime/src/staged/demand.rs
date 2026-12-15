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
use crate::bitset::{BitRows, BitSet, INLINE_WORDS, slot_bit, words_contain, words_for};
use crate::bytecode::unfold::visit_reads;
use crate::bytecode::{
    ImmediateRole, Operand, Register, WideInstruction, instruction_successors, reachable_from,
};
use smallvec::SmallVec;

#[cfg(test)]
mod tests;

/// The wrapping sums of one function's code and the reads that take their low 32 bits.
#[derive(Clone, Debug, Default)]
pub struct Wraps {
    /// Each pc's: whether its instruction is a wrapping int32 sum.
    pub wrapping: BitSet,
    /// Each pc's registers it reads as a wrapping sum's int32 (every definition that reaches it wraps).
    low: BitRows,
    columns: Columns,
}

impl Wraps {
    /// Whether the read of `register` at `pc` takes a wrapping sum's int32.
    pub fn reads_low(&self, pc: usize, register: Register) -> bool {
        pc < self.wrapping.len()
            && self
                .columns
                .index(register)
                .is_some_and(|index| words_contain(self.low.row(pc), index))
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
    // Greatest fixpoint: start with every eligible sum, including mutually
    // supporting chains and loops. Only an actual counterexample removes one.
    let mut points = Vec::new();
    let wrapping = BitSet::from_fn(code.len(), |pc| {
        let Some(operands) = sum(operation(pc)) else {
            return false;
        };
        if code[pc].split_return().1 {
            return false;
        }
        if points.is_empty() {
            points = Point::graph(code);
        }
        points[pc].candidate(operands, |operand| int32(pc, operand))
    });
    if wrapping.iter().next().is_none() {
        return Wraps {
            wrapping,
            ..Wraps::default()
        };
    }
    Flow::new(code, registers, &points, wrapping).solve(&points)
}

/// The operands of `operation` where it is a Number `+` or `-` (an increment or decrement too).
fn sum(operation: Option<NumberOperation>) -> Option<[Operand; 2]> {
    match operation? {
        NumberOperation::Arithmetic(arithmetic) if arithmetic.operation.is_additive() => {
            Some([arithmetic.left, arithmetic.right])
        }
        NumberOperation::IncDec(step) => Some([Operand::register(step.source); 2]),
        NumberOperation::Arithmetic { .. } |
        NumberOperation::Relation { .. } |
        NumberOperation::RelationValue { .. } |
        NumberOperation::Bitwise { .. } |
        NumberOperation::Remainder { .. } |
        NumberOperation::Unary { .. } |
        NumberOperation::BitwiseNot { .. } |
        NumberOperation::ToNumeric { .. } |
        NumberOperation::Math { .. } |
        NumberOperation::Extreme { .. } |
        NumberOperation::Imul { .. } |
        NumberOperation::IntCase { .. } => None,
    }
}

/// Decode the reads once. Only a bitwise operation truncates unconditionally.
/// A reader whose registers the renamer cannot name observes the entire frame.
fn reads(instruction: WideInstruction) -> (Option<Reads>, bool) {
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        let mut reads = Reads::new();
        let complete = visit_reads(instruction, &mut |register| reads.push(register));
        return (complete.then_some(reads), false);
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let operation = super::numeric::binary_operation(
        instruction.binary_operator(),
        instruction.result_register(),
        left,
        right,
    );
    let registers = [left, right]
        .into_iter()
        .filter_map(Operand::register_index)
        .collect();
    (
        Some(registers),
        matches!(operation, Some(NumberOperation::Bitwise(_))),
    )
}

/// Only a candidate destination can ever supply a wrapping definition.
/// Rank in the initial set is stable as counterexamples remove candidates.
/// Keep direct indices if compression would save no matrix words.
#[derive(Clone, Debug, Default)]
struct Columns {
    width: usize,
    groups: SmallVec<[(u64, usize); INLINE_WORDS]>,
}

impl Columns {
    fn new(registers: usize, points: &[Point], wrapping: &BitSet) -> Self {
        let words = words_for(registers);
        let direct = Self {
            width: registers,
            groups: SmallVec::new(),
        };
        if words <= 1 {
            return direct;
        }
        let mut groups: SmallVec<[(u64, usize); INLINE_WORDS]> = smallvec::smallvec![(0_u64, 0); words];
        for pc in wrapping.iter() {
            let register = points[pc].definition.expect("candidate has a destination");
            let (word, bit) = slot_bit(usize::from(register));
            groups[word].0 |= bit;
        }
        let mut width = 0;
        for (mask, first) in &mut groups {
            *first = width;
            width += mask.count_ones() as usize;
        }
        if words_for(width) == words {
            direct
        } else {
            Self { width, groups }
        }
    }

    fn index(&self, register: Register) -> Option<usize> {
        let index = usize::from(register);
        if self.groups.is_empty() {
            return (index < self.width).then_some(index);
        }
        let (word, bit) = slot_bit(index);
        let &(mask, first) = self.groups.get(word)?;
        (mask & bit != 0).then(|| first + (mask & (bit - 1)).count_ones() as usize)
    }
}

/// Each point records only counterexamples. A register in `blocked` has a
/// reaching non-wrapping definition. A register in `whole` has a reader of
/// the full result. Both sets grow, so a sum can lose permission only once.
struct Flow {
    blocked: BitRows,
    whole: BitRows,
    reachable: BitSet,
    wrapping: BitSet,
    scratch: SmallVec<[u64; INLINE_WORDS]>,
    columns: Columns,
}

type Neighbors = SmallVec<[usize; 2]>;
type Reads = SmallVec<[Register; 2]>;

struct Point {
    definition: Option<Register>,
    reads: Option<Reads>,
    truncates: bool,
    /// Operands whose integer representation must come from a wrapping definition.
    required: Reads,
    next: Neighbors,
    previous: Neighbors,
}

impl Point {
    fn graph(code: &[WideInstruction]) -> Vec<Self> {
        let mut points: Vec<_> = code
            .iter()
            .enumerate()
            .map(|(pc, &instruction)| Self::new(pc, instruction, code.len()))
            .collect();
        for pc in 0..points.len() {
            for edge in 0..points[pc].next.len() {
                let target = points[pc].next[edge];
                points[target].previous.push(pc);
            }
        }
        points
    }

    fn new(pc: usize, instruction: WideInstruction, len: usize) -> Self {
        let (reads, truncates) = reads(instruction);
        let mut next = instruction_successors(pc, instruction);
        next.retain(|target| *target < len);
        Self {
            definition: instruction.defined_register(),
            reads,
            truncates,
            required: Reads::new(),
            next,
            previous: Neighbors::new(),
        }
    }

    fn candidate(&mut self, operands: [Operand; 2], known: impl Fn(Operand) -> bool) -> bool {
        for operand in operands {
            if !known(operand) {
                let Some(register) = operand.register_index() else {
                    return false;
                };
                self.required.push(register);
            }
        }
        self.definition.is_some()
    }
}

impl Flow {
    fn new(code: &[WideInstruction], registers: usize, points: &[Point], wrapping: BitSet) -> Self {
        let columns = Columns::new(registers, points, &wrapping);
        let width = columns.width;
        Self {
            blocked: BitRows::new(code.len(), width),
            whole: BitRows::new(code.len(), width),
            reachable: reachable_from(code, [0]),
            wrapping,
            scratch: smallvec::smallvec![0; words_for(width)],
            columns,
        }
    }

    fn rejects(&self, pc: usize, point: &Point) -> bool {
        point
            .definition
            .and_then(|r| self.columns.index(r))
            .is_some_and(|column| words_contain(self.whole.row(pc), column))
            || point.required.iter().any(|&r| {
                !self.reachable.contains(pc)
                    || self
                        .columns
                        .index(r)
                        .is_none_or(|column| words_contain(self.blocked.row(pc), column))
            })
    }

    fn forward(&mut self, pc: usize, point: &Point, work: &mut BitSet) {
        if !self.reachable.contains(pc) {
            return;
        }
        self.scratch.copy_from_slice(self.blocked.row(pc));
        if let Some(column) = point.definition.and_then(|r| self.columns.index(r)) {
            let (word, bit) = slot_bit(column);
            if self.wrapping.contains(pc) {
                self.scratch[word] &= !bit;
            } else {
                self.scratch[word] |= bit;
            }
        }
        for &target in &point.next {
            if self.blocked.join(target, &self.scratch) {
                work.insert(target);
            }
        }
    }

    fn backward(&mut self, pc: usize, point: &Point, work: &mut BitSet) {
        self.scratch.copy_from_slice(self.whole.row(pc));
        if let Some(column) = point.definition.and_then(|r| self.columns.index(r)) {
            let (word, bit) = slot_bit(column);
            self.scratch[word] &= !bit;
        }
        // Unread and Low32 have the same effect on eligibility. A sum whose
        // result is needed whole was already rejected by this transfer.
        match &point.reads {
            None => self.scratch.fill(u64::MAX),
            Some(reads) if !point.truncates && !self.wrapping.contains(pc) => {
                for column in reads.iter().filter_map(|&r| self.columns.index(r)) {
                    let (word, bit) = slot_bit(column);
                    self.scratch[word] |= bit;
                }
            }
            Some(_) => {}
        }
        for &source in &point.previous {
            if self.whole.join(source, &self.scratch) {
                work.insert(work.len() - 1 - source);
            }
        }
    }

    fn solve(mut self, points: &[Point]) -> Wraps {
        // At entry no register was produced by a wrapping sum.
        self.blocked.row_mut(0).fill(u64::MAX);
        // The first half queues forward transfers in program order. The
        // second queues backward transfers in reverse order. Only losing
        // wrapping permission changes the transfer in the other direction.
        const DIRECTIONS: usize = 2;
        let tasks = DIRECTIONS * points.len();
        crate::dataflow::propagate(BitSet::from_fn(tasks, |_| true), |task, work| {
            let opposite = tasks - 1 - task;
            let pc = task.min(opposite);
            let point = &points[pc];
            if self.wrapping.contains(pc) && self.rejects(pc, point) {
                self.wrapping.remove(pc);
                work.insert(opposite);
            }
            if task == pc {
                self.forward(pc, point, work);
            } else {
                self.backward(pc, point, work);
            }
        });
        for (pc, point) in points.iter().enumerate() {
            let row = self.blocked.row_mut(pc);
            if self.reachable.contains(pc) && (point.truncates || self.wrapping.contains(pc)) {
                row.iter_mut().for_each(|word| *word = !*word);
            } else {
                row.fill(0);
            }
        }
        Wraps {
            wrapping: self.wrapping,
            low: self.blocked,
            columns: self.columns,
        }
    }
}
