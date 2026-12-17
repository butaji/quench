//! What a row's control proves for its edges: the branch-table entries a selector may pick, and
//! the operand intervals an undecided Number relation leaves on each edge of its jump
//! (`abstract_stage::refine`).

use super::super::Edge;
use super::super::abstract_stage::AbstractValue;
use super::super::abstract_stage::refine::{self, Pending};
use super::{AbstractFrame, int_type};
use crate::bytecode::{Operand, Register};
use crate::typed_ir::{IntRange, Reals, Type};

/// The entries of a branch table a selector may pick: the inclusive range `first..=last` of entry
/// indices (`Edge::Entry`), the last of which is the default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableEntries {
    pub first: u32,
    pub last: u32,
}

impl TableEntries {
    /// The entries a selector within `range` picks of a table of `count` entries: a selector is an
    /// unsigned index clamped to the default, so a negative one picks the default alone and a range
    /// straddling zero may pick any entry from the first.
    pub fn picked(range: IntRange, count: u32) -> Self {
        let last = count.saturating_sub(1);
        if range.max < 0 {
            return Self { first: last, last };
        }
        if range.min < 0 {
            return Self { first: 0, last };
        }
        let clamp = |selector: i64| selector.min(i64::from(last)) as u32;
        Self {
            first: clamp(range.min),
            last: clamp(range.max),
        }
    }

    /// Whether entry `index` is one the selector may pick.
    pub fn contains(&self, index: usize) -> bool {
        (self.first as usize..=self.last as usize).contains(&index)
    }
}

/// The operands a relation compares, left then right.
const RELATION_OPERANDS: usize = 2;

/// The Number operands a row read last, with the words it read them as.
pub type Compared = [Option<(Operand, AbstractValue)>; RELATION_OPERANDS];

/// No operand read yet: where every row starts.
pub const NOTHING_COMPARED: Compared = [None; RELATION_OPERANDS];

/// The edge a jump takes where its condition is `taken`.
fn edge_of(taken: bool) -> Edge {
    if taken { Edge::Target } else { Edge::Following }
}

/// The register an operand names, where it is one.
fn register_of(operand: Operand) -> Option<Register> {
    operand.register_index()
}

impl AbstractFrame {
    /// A comparison can test a register and consume a saved copy.
    /// Only copies surviving every incoming path share the refinement.
    pub(in crate::staged) fn refine_copies(
        &mut self, register: Register, ty: Type, edge: Edge, accepts: impl Fn(Type) -> bool,
    ) {
        self.refinements.push((register, ty, edge));
        for &copy in self.copies.group(&register) {
            if copy != register && accepts(self.slot(copy).ty) {
                self.refinements.push((copy, ty, edge));
            }
        }
    }

    /// Narrows binary64 `register` to the Numbers `reals` (an edge's bound).
    pub fn bound(&mut self, register: Register, reals: Reals) {
        self.slots.refine(register, |slot| {
            let narrowed = AbstractValue::number(reals);
            slot.value = match narrowed.word.as_constant() {
                Some(_) => narrowed,
                None => AbstractValue {
                    reals,
                    ..slot.value
                },
            };
        });
    }

    /// Records that the running row read `operand` as the Number word `word`.
    pub(in crate::staged) fn read_number(&mut self, operand: Operand, word: AbstractValue) {
        self.compared = [self.compared[1], Some((operand, word))];
    }

    /// The operands the relation compared, left then right, where the row read them last and a
    /// register as the word it compared (a constant's word is the stage's own); `None` where the reads do not match the relation's words.
    fn compared_operands(&self, pending: &Pending) -> Option<[Operand; 2]> {
        let [Some(left), Some(right)] = self.compared else {
            return None;
        };
        let matches = |(operand, word): (Operand, AbstractValue), compared: AbstractValue| {
            register_of(operand).is_none() || word == compared
        };
        (matches(left, pending.words[0]) && matches(right, pending.words[1]))
            .then_some([left.0, right.0])
    }

    /// The int32 range a compared operand holds: its register's type, else its word's.
    fn compared_range(&self, operand: Operand, word: AbstractValue) -> IntRange {
        let typed = register_of(operand).and_then(|register| self.slot(register).ty.int_range());
        typed
            .or_else(|| int_type(word).int_range())
            .unwrap_or(IntRange::FULL)
    }

    /// Records, for both edges of the jump reading `pending`, what the relation proves of each
    /// compared register.
    pub(super) fn relation_edges(&mut self, pending: Pending) {
        let Some(operands) = self.compared_operands(&pending) else {
            return;
        };
        for taken in [true, false] {
            let holds = taken == pending.holds;
            match pending.int32 {
                true => self.int_edge(&pending, operands, holds, edge_of(taken)),
                false => self.real_edge(&pending, operands, holds, edge_of(taken)),
            }
        }
    }

    /// The int32 ranges an int32 relation proves on `edge`.
    fn int_edge(&mut self, pending: &Pending, operands: [Operand; 2], holds: bool, edge: Edge) {
        let ranges = [0, 1].map(|side| self.compared_range(operands[side], pending.words[side]));
        let narrowed = refine::ints(pending.relation, holds, ranges);
        for (operand, range) in operands.into_iter().zip(narrowed) {
            if let (Some(register), Some(range)) = (register_of(operand), range) {
                self.refine_copies(register, Type::int(range), edge, |ty| ty.is_int32());
            }
        }
    }

    /// The Numbers a binary64 relation proves on `edge`, for the binary64 registers compared.
    fn real_edge(&mut self, pending: &Pending, operands: [Operand; 2], holds: bool, edge: Edge) {
        let reals = pending.words.map(AbstractValue::reals);
        let Some(narrowed) = refine::reals(pending.relation, holds, reals) else {
            return;
        };
        for (operand, reals) in operands.into_iter().zip(narrowed) {
            let register = register_of(operand);
            if let Some(register) = register.filter(|&at| !self.slot(at).ty.is_int32()) {
                self.bounds.push((register, reals, edge));
            }
        }
    }
}
