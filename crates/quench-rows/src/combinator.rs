//! Combinators: the only way to build a row out of rows. The glue is four forms: `seq`, `branch` (a guard is a branch
//! whose other arm leaves), `loop_` and `call`. Each carries the cost and effects of its parts, so fusion is
//! `compose` of mapped rows and never a hand-written body.

use crate::algebra::{CostOf, TraceOf, map};
use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};
use crate::trace::Trace;
use crate::{Ir, Effects};

/// What a branch tests. `Pure` has no effect and no cost; `Fact` is a proven fact checked at its edge, and its
/// failure leaves the straight line (a guard).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Test {
    Pure,
    Fact(u32),
}

/// How often a loop body runs: a fixed count, or a trip fact with its static estimate (what cost prices it at).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trip {
    Fixed(u64),
    Fact { fact: u32, estimate: u64 },
}

impl Trip {
    pub const fn estimate(self) -> u64 {
        match self {
            Trip::Fixed(count) | Trip::Fact { estimate: count, .. } => count,
        }
    }
}

/// A row built from rows. Values compare and hash, so a rewrite rule can match and pick among them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Combinator {
    /// The unit of `seq`: no step.
    Id,
    /// One staged row.
    Leaf(RowRef),
    /// A maximal straight-line sequence of at least two staged rows.
    Run(Vec<RowRef>),
    /// `first`, then `then`: a miss in `first` leaves before `then` runs.
    Seq(Box<Combinator>, Box<Combinator>),
    /// Leaves the straight line to the residual's exit (a miss). Runs nothing itself: the miss arm of a guard.
    Leave,
    /// `taken` where `test` holds, else `other`.
    Branch { test: Test, taken: Box<Combinator>, other: Box<Combinator> },
    /// `body` repeated over `trip`.
    Loop { trip: Trip, body: Box<Combinator> },
    /// A call of a program's function (`region::Program`): its cost and effects are its region's, which the projection
    /// that sees the whole program reads; alone it is a call's.
    Call(FunctionId),
}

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
        let Self::Branch { test: Test::Fact(fact), taken, other } = self else { return None };
        let (Self::Leaf(leaf), Self::Leave) = (taken.as_ref(), other.as_ref()) else { return None };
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
            Self::Seq(..) | Self::Leave | Self::Branch { .. } | Self::Loop { .. } | Self::Call(_) => None,
        }
    }

    /// A block in execution order: `seq` folded over its rows. `seq` keeps adjacent leaves in one `Run`, so the fold
    /// builds the block flat, without a tree node per instruction.
    pub fn sequence(rows: impl Iterator<Item = RowRef>) -> Self {
        rows.map(Self::leaf).fold(Self::Id, Self::seq)
    }

    pub const fn call(function: FunctionId) -> Self {
        Combinator::Call(function)
    }
    /// `taken` where `test` holds. A pure branch whose arms are equal is its arm.
    pub fn branch(test: Test, taken: Combinator, other: Combinator) -> Self {
        match test {
            Test::Pure if taken == other => taken,
            Test::Pure | Test::Fact(_) => Combinator::Branch { test, taken: Box::new(taken), other: Box::new(other) },
        }
    }
    /// A guard: `row` where `fact` holds, else a miss that leaves the straight line.
    pub fn guard(fact: u32, row: Combinator) -> Self {
        Self::branch(Test::Fact(fact), row, Combinator::Leave)
    }
    pub fn loop_(trip: Trip, body: Combinator) -> Self {
        Combinator::Loop { trip, body: Box::new(body) }
    }
    /// A loop over a trip fact: `trip` names the fact, `trips` is its static estimate.
    pub fn kernel(trip: u32, trips: u64, body: Combinator) -> Self {
        Self::loop_(Trip::Fact { fact: trip, estimate: trips }, body)
    }

    /// The cost of running this combinator once, from the one row table: the cost algebra's image, additive along `seq`.
    pub fn cost(&self, table: &impl RowTable) -> Ir {
        map(&mut CostOf(table), self)
    }

    /// The ordered trace of this combinator: the trace algebra's image, its steps in the order they run.
    pub fn trace(&self, table: &impl RowTable) -> Trace {
        map(&mut TraceOf(table), self)
    }

    /// The union of the trace's steps: a derived helper, which forgets the order `trace` keeps.
    pub fn effects(&self, table: &impl RowTable) -> Effects {
        self.trace(table).summary()
    }

    /// The rows this combinator runs, in order.
    pub fn rows(&self, out: &mut Vec<RowRef>) {
        match self {
            Combinator::Id | Combinator::Leave | Combinator::Call(_) => {}
            Combinator::Leaf(row) => out.push(*row),
            Combinator::Run(rows) => out.extend_from_slice(rows),
            Combinator::Seq(a, b) => {
                a.rows(out);
                b.rows(out);
            }
            Combinator::Branch { taken, other, .. } => {
                taken.rows(out);
                other.rows(out);
            }
            Combinator::Loop { body, .. } => body.rows(out),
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
            Combinator::call(FunctionId::from_raw(1)), leaf(5), leaf(6), leaf(7),
        ];
        let left = parts.clone().into_iter().fold(Combinator::id(), Combinator::seq);
        let right = parts.into_iter().rfold(Combinator::id(), |tail, row| Combinator::seq(row, tail));
        assert_eq!(left, right);
        assert!(left.linear_rows().is_none());
        assert_eq!(left.cost(&Table), Ir::measured(40));
        assert!(left.effects(&Table).contains(Effects::MAY_EXIT | Effects::CONTROL));
        let mut rows = Vec::new();
        left.rows(&mut rows);
        assert_eq!(rows, (1..=7).map(|op| RowRef::new(op, 0)).collect::<Vec<_>>());
    }

    #[test]
    fn long_blocks_have_bounded_traversal_depth() {
        let rows = (0..=u16::MAX).map(|form| RowRef::new(3, form));
        let block = Combinator::sequence(rows.clone());
        assert_eq!(block.cost(&Table), Ir::measured(3 * 65536));
        assert_eq!(block.effects(&Table), Effects::WRITES_HEAP);
        let mut out = Vec::new();
        block.rows(&mut out);
        assert!(rows.eq(out));
    }

    #[test]
    fn cost_and_effects_add_along_composition() {
        let fused = Combinator::seq(leaf(1), leaf(3));
        assert_eq!(fused.cost(&Table), Ir::measured(4));
        assert_eq!(fused.effects(&Table), Effects::WRITES_HEAP);
        let quick = Combinator::guard(9, fused.clone());
        assert_eq!(quick.cost(&Table), Ir::measured(6));
        assert!(quick.effects(&Table).contains(Effects::MAY_EXIT));
        let loop_ = Combinator::kernel(0, 10, fused);
        assert_eq!(loop_.cost(&Table), Ir::measured(40));
        let mut rows = Vec::new();
        loop_.rows(&mut rows);
        assert_eq!(rows, vec![RowRef::new(1, 0), RowRef::new(3, 0)]);
    }
}
