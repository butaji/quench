//! Combinators: the only way to build a row out of rows. The glue is exactly four: `seq` (a fused pair or run),
//! `branch` (a choice on a row's result), `loop_` (a body repeated over a trip fact) and `call` (a program's function).
//! `guard` is the one fact-checked edge a quickened form adds. Each combinator's effects are the join of its parts'
//! (`trace`), so a composite's effects are derived and never written by hand: fusion and stencils are `compose`.

use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};
use crate::trace::{Step, Trace};
use crate::{Cost, Effects};

/// A row built from rows. Values compare and hash, so a rewrite rule can match and pick among them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Combinator {
    /// The unit of `seq`: no step.
    Id,
    /// One staged row.
    Leaf(RowRef),
    /// A maximal straight-line sequence of at least two staged rows.
    Run(Vec<RowRef>),
    /// Sequential composition across a guard, loop, branch or call boundary.
    /// `first`, then `then`: a miss in `first` leaves before `then` runs.
    Seq(Box<Combinator>, Box<Combinator>),
    /// `row` where `fact` holds: the fact is proven at the edge where it is cheaper than the guard, else checked once.
    Guard { fact: u32, row: Box<Combinator> },
    /// `body` repeated over a trip fact (`trip` names it; `trips` is its static estimate for cost). The loop:
    /// its effects are the body's join, marked as control, and its body is never unrolled.
    Loop { trip: u32, trips: u64, body: Box<Combinator> },
    /// `test`, then `taken` or `otherwise` by the test's result. Its effects are the join of the three parts' (the
    /// test's trace, then one step that is the union of both arms and leaves the straight line).
    Branch { test: Box<Combinator>, taken: Box<Combinator>, otherwise: Box<Combinator> },
    /// A call of a program's function (`region::Program`): its cost and effects are its region's, which the projection
    /// that sees the whole program reads; alone it is a call's.
    Call(FunctionId),
}

/// The effects of a call alone: control, a throw, and any heap access the callee may make.
const CALL_EFFECTS: Effects =
    Effects::CONTROL.union(Effects::MAY_THROW).union(Effects::READS_HEAP).union(Effects::WRITES_HEAP);

/// The single-site subset of the algebra. Keep it inline in the memo and its reverse index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuardedLeaf {
    pub fact: u32,
    pub leaf: RowRef,
}

impl GuardedLeaf {
    pub fn combinator(self) -> Combinator {
        Combinator::guard(self.fact, Combinator::leaf(self.leaf))
    }
}

impl Combinator {
    pub fn guarded_leaf(&self) -> Option<GuardedLeaf> {
        let Self::Guard { fact, row } = self else { return None };
        let Self::Leaf(leaf) = row.as_ref() else { return None };
        Some(GuardedLeaf { fact: *fact, leaf: *leaf })
    }

    pub const fn id() -> Self {
        Combinator::Id
    }
    pub const fn leaf(row: RowRef) -> Self {
        Combinator::Leaf(row)
    }
    /// Keep adjacent leaves together and associate the remaining boundaries to the right.
    pub fn seq(first: Self, then: Self) -> Self {
        match (first, then) {
            (Self::Id, row) | (row, Self::Id) => row,
            (Self::Seq(a, b), c) => Self::seq(*a, Self::seq(*b, c)),
            (Self::Leaf(a), Self::Leaf(b)) => Self::Run(vec![a, b]),
            (Self::Run(mut rows), Self::Leaf(row)) => {
                rows.push(row);
                Self::Run(rows)
            }
            (Self::Leaf(row), Self::Run(mut rows)) => {
                rows.insert(0, row);
                Self::Run(rows)
            }
            (Self::Run(mut rows), Self::Run(tail)) => {
                rows.extend(tail);
                Self::Run(rows)
            }
            (a, Self::Seq(mut head, tail)) if a.linear_rows().is_some() && head.linear_rows().is_some() => {
                *head = Self::seq(a, *head);
                Self::Seq(head, tail)
            }
            (a, b) => Self::Seq(Box::new(a), Box::new(b)),
        }
    }

    /// Borrow a straight-line run without flattening away guards, branches, loops or calls.
    pub fn linear_rows(&self) -> Option<&[RowRef]> {
        match self {
            Self::Id => Some(&[]),
            Self::Leaf(row) => Some(core::slice::from_ref(row)),
            Self::Run(rows) => Some(rows),
            _ => None,
        }
    }

    /// A call of `function`: its cost and effects are the call's (`call_cost`, `CALL_EFFECTS`).
    pub const fn call(function: FunctionId) -> Self {
        Combinator::Call(function)
    }
    pub fn guard(fact: u32, row: Combinator) -> Self {
        Combinator::Guard { fact, row: Box::new(row) }
    }
    /// The loop over `body`: see `Combinator::Loop`.
    pub fn loop_(trip: u32, trips: u64, body: Combinator) -> Self {
        Combinator::Loop { trip, trips, body: Box::new(body) }
    }
    /// `test`, then `taken` or `otherwise`: see `Combinator::Branch`.
    pub fn branch(test: Combinator, taken: Combinator, otherwise: Combinator) -> Self {
        Combinator::Branch { test: Box::new(test), taken: Box::new(taken), otherwise: Box::new(otherwise) }
    }

    /// The cost of running this combinator once, from the one row table: additive along `seq`.
    pub fn cost(&self, table: &impl RowTable) -> Cost {
        match self {
            Combinator::Id => Cost::ZERO,
            Combinator::Leaf(row) => table.cost(*row),
            Combinator::Run(rows) => rows.iter().fold(Cost::ZERO, |sum, row| sum + table.cost(*row)),
            Combinator::Seq(a, b) => a.cost(table) + b.cost(table),
            Combinator::Guard { fact, row } => table.guard_cost(*fact) + row.cost(table),
            Combinator::Loop { trips, body, .. } => body.cost(table).times(*trips),
            Combinator::Branch { test, taken, otherwise } => {
                test.cost(table) + Cost::ir(taken.cost(table).ir.max(otherwise.cost(table).ir))
            }
            Combinator::Call(_) => table.call_cost(),
        }
    }

    /// The ordered trace of this combinator: its steps in the order they run. `seq` concatenates; a guard's exit comes
    /// before its row; a loop is one loop step over its body's summary; a branch is its test, then one join step over
    /// both arms; a call is one opaque step.
    pub fn trace(&self, table: &impl RowTable) -> Trace {
        match self {
            Combinator::Id => Trace::pure(),
            Combinator::Leaf(row) => Trace::of(Step::Atom(table.effects(*row))),
            Combinator::Run(rows) => Trace::atoms(rows.iter().map(|row| table.effects(*row))),
            Combinator::Seq(a, b) => a.trace(table).then(b.trace(table)),
            Combinator::Guard { row, .. } => Trace::of(Step::Atom(Effects::MAY_EXIT)).then(row.trace(table)),
            Combinator::Loop { body, .. } => {
                Trace::of(Step::Loop(body.trace(table).summary().union(Effects::CONTROL)))
            }
            Combinator::Branch { test, taken, otherwise } => {
                let arms = taken.effects(table).union(otherwise.effects(table));
                test.trace(table).then(Trace::of(Step::Branch(arms.union(Effects::CONTROL))))
            }
            Combinator::Call(_) => Trace::of(Step::Opaque(CALL_EFFECTS)),
        }
    }

    /// The union of the trace's steps: a derived helper, which forgets the order `trace` keeps.
    pub fn effects(&self, table: &impl RowTable) -> Effects {
        self.trace(table).summary()
    }

    /// The rows this combinator runs, in order.
    pub fn rows(&self, out: &mut Vec<RowRef>) {
        match self {
            Combinator::Id | Combinator::Call(_) => {}
            Combinator::Leaf(row) => out.push(*row),
            Combinator::Run(rows) => out.extend_from_slice(rows),
            Combinator::Seq(a, b) => {
                a.rows(out);
                b.rows(out);
            }
            Combinator::Guard { row, .. } => row.rows(out),
            Combinator::Loop { body, .. } => body.rows(out),
            Combinator::Branch { test, taken, otherwise } => {
                test.rows(out);
                taken.rows(out);
                otherwise.rows(out);
            }
        }
    }
}

/// A block is the `seq` of its parts, in order: the one way a straight-line run is built (`seq` keeps adjacent
/// leaves in one `Run`, so a block of any length stays flat).
impl FromIterator<Combinator> for Combinator {
    fn from_iter<I: IntoIterator<Item = Combinator>>(parts: I) -> Self {
        parts.into_iter().fold(Self::Id, Self::seq)
    }
}

/// `first`, then `then`: the algebra's composition, the one `Combinator::seq` defines.
pub fn compose(first: Combinator, then: Combinator) -> Combinator {
    Combinator::seq(first, then)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Table, leaf};

    #[test]
    fn seq_is_a_category() {
        let (a, b, c) = (leaf(1), leaf(2), leaf(3));
        let left = Combinator::seq(Combinator::seq(a.clone(), b.clone()), c.clone());
        let right = Combinator::seq(a.clone(), Combinator::seq(b, c));
        assert_eq!(left, right);
        assert_eq!(Combinator::seq(Combinator::id(), a.clone()), a);
        assert_eq!(Combinator::seq(a.clone(), Combinator::id()), a);
    }

    #[test]
    fn compose_is_seq() {
        assert_eq!(compose(leaf(1), leaf(3)), Combinator::seq(leaf(1), leaf(3)));
    }

    #[test]
    fn sequences_preserve_order_and_forms() {
        let rows = [RowRef::new(3, 1), RowRef::new(1, 2), RowRef::new(3, 4)];
        for end in 0..=rows.len() {
            let prefix = rows[..end].iter().copied();
            let expected = prefix.clone().map(Combinator::leaf).fold(Combinator::id(), Combinator::seq);
            let sequence: Combinator = prefix.map(Combinator::leaf).collect();
            assert_eq!(sequence, expected);
            assert_eq!(sequence.linear_rows(), Some(&rows[..end]));
        }
    }

    #[test]
    fn linear_runs_stop_at_effect_and_control_boundaries() {
        let parts = [
            leaf(1), leaf(2), Combinator::guard(9, leaf(3)), leaf(4),
            Combinator::call(FunctionId(1)), leaf(5), leaf(6), leaf(7),
        ];
        let left = parts.clone().into_iter().fold(Combinator::id(), Combinator::seq);
        let right = parts.into_iter().rfold(Combinator::id(), |tail, row| Combinator::seq(row, tail));
        assert_eq!(left, right);
        assert!(left.linear_rows().is_none());
        assert_eq!(left.cost(&Table), Cost::ir(40));
        assert!(left.effects(&Table).contains(Effects::MAY_EXIT | Effects::CONTROL));
        let mut rows = Vec::new();
        left.rows(&mut rows);
        assert_eq!(rows, (1..=7).map(|op| RowRef::new(op, 0)).collect::<Vec<_>>());
    }

    #[test]
    fn long_blocks_have_bounded_traversal_depth() {
        let rows = (0..=u16::MAX).map(|form| RowRef::new(3, form));
        let block: Combinator = rows.clone().map(Combinator::leaf).collect();
        assert_eq!(block.cost(&Table), Cost::ir(3 * 65536));
        assert_eq!(block.effects(&Table), Effects::WRITES_HEAP);
        let mut out = Vec::new();
        block.rows(&mut out);
        assert!(rows.eq(out));
    }

    #[test]
    fn cost_and_effects_add_along_composition() {
        let fused = Combinator::seq(leaf(1), leaf(3));
        assert_eq!(fused.cost(&Table), Cost::ir(4));
        assert_eq!(fused.effects(&Table), Effects::WRITES_HEAP);
        let quick = Combinator::guard(9, fused.clone());
        assert_eq!(quick.cost(&Table), Cost::ir(6));
        assert!(quick.effects(&Table).contains(Effects::MAY_EXIT));
        let loop_ = Combinator::loop_(0, 10, fused);
        assert_eq!(loop_.cost(&Table), Cost::ir(40));
        let mut rows = Vec::new();
        loop_.rows(&mut rows);
        assert_eq!(rows, vec![RowRef::new(1, 0), RowRef::new(3, 0)]);
    }
}
