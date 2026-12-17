//! The forward half of the demanded-bits fold: which wrapping sums survive their counterexamples. A
//! point is one instruction of the body, with the registers it must read as int32s from wrapping
//! definitions; `Flow` keeps, per point, the registers a non-wrapping definition reaches.

use super::Wraps;
use super::columns::Columns;
use crate::bitset::{BitRows, BitSet, INLINE_WORDS, slot_bit, words_contain, words_for};
use crate::bytecode::{Operand, Register, WideInstruction, instruction_successors, reachable_from};
use crate::staged::solved_fold::{Reads, reads};
use smallvec::SmallVec;

/// Each point records only counterexamples. A register in `blocked` has a
/// reaching non-wrapping definition. The set grows, so a sum can lose
/// permission only once.
pub(super) struct Flow {
    blocked: BitRows,
    reachable: BitSet,
    wrapping: BitSet,
    scratch: SmallVec<[u64; INLINE_WORDS]>,
    columns: Columns,
}

type Neighbors = SmallVec<[usize; 2]>;

pub(super) struct Point {
    pub(super) definition: Option<Register>,
    truncates: bool,
    /// Operands whose integer representation must come from a wrapping definition.
    required: Reads,
    next: Neighbors,
    previous: Neighbors,
}

impl Point {
    /// Builds the body's point table once, before the fixpoint runs over it.
    #[cold]
    pub(super) fn graph(code: &[WideInstruction]) -> Vec<Self> {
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
        let truncates = reads(instruction).1;
        let mut next = instruction_successors(pc, instruction);
        next.retain(|target| *target < len);
        Self {
            definition: instruction.defined_register(),
            truncates,
            required: Reads::new(),
            next,
            previous: Neighbors::new(),
        }
    }

    pub(super) fn candidate(&mut self, operands: [Operand; 2], known: impl Fn(Operand) -> bool) -> bool {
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
    pub(super) fn new(code: &[WideInstruction], registers: usize, points: &[Point], wrapping: BitSet) -> Self {
        let columns = Columns::new(registers, points, &wrapping);
        let width = columns.width;
        Self {
            blocked: BitRows::new(code.len(), width),
            reachable: reachable_from(code, [0]),
            wrapping,
            scratch: smallvec::smallvec![0; words_for(width)],
            columns,
        }
    }

    fn rejects(&self, pc: usize, point: &Point) -> bool {
        point.required.iter().any(|&r| {
            !self.reachable.contains(pc)
                || self
                    .columns
                    .index(r)
                    .is_none_or(|column| words_contain(self.blocked.row(pc), column))
        })
    }

    fn forward(&mut self, pc: usize, point: &Point, work: &mut crate::dataflow::Pending) {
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

    pub(super) fn solve(mut self, points: &[Point]) -> Wraps {
        // At entry no register was produced by a wrapping sum.
        self.blocked.row_mut(0).fill(u64::MAX);
        // Losing permission changes only the forward transfer from that sum, which runs again in the same visit.
        crate::dataflow::propagate(crate::dataflow::Pending::all(points.len()), |pc, work| {
            let point = &points[pc];
            if self.wrapping.contains(pc) && self.rejects(pc, point) {
                self.wrapping.remove(pc);
            }
            self.forward(pc, point, work);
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
