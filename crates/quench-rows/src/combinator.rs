//! Combinators: the only way to build a row out of rows. A fused pair is `seq`, a quickened form is `guard`, a loop
//! kernel is `kernel`; each carries the cost and effects of its parts, so fusion is specialize(compose(rows)) and
//! never a hand-written body.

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
    /// `first`, then `then`: a miss in `first` leaves before `then` runs.
    Seq(Box<Combinator>, Box<Combinator>),
    /// `row` where `fact` holds: the fact is proven at the edge where it is cheaper than the guard, else checked once.
    Guard { fact: u32, row: Box<Combinator> },
    /// `body` repeated over a trip fact (`trip` names it; `trips` is its static estimate for cost).
    Kernel { trip: u32, trips: u64, body: Box<Combinator> },
    /// A call of a program's function (`region::Program`): its cost and effects are its region's, which the projection
    /// that sees the whole program reads; alone it is a call's.
    Call(FunctionId),
}

/// The effects of a call alone: control, a throw, and any heap access the callee may make.
const CALL_EFFECTS: Effects =
    Effects::CONTROL.union(Effects::MAY_THROW).union(Effects::READS_HEAP).union(Effects::WRITES_HEAP);

impl Combinator {
    pub const fn id() -> Self {
        Combinator::Id
    }
    pub const fn leaf(row: RowRef) -> Self {
        Combinator::Leaf(row)
    }
    /// Sequential composition: the documented name is `compose` (a free function below); this is its definition.
    /// Normalized so `seq` is associative (right-nested) and `Id` is its unit.
    pub fn seq(first: Combinator, then: Combinator) -> Self {
        match (first, then) {
            (Combinator::Id, row) | (row, Combinator::Id) => row,
            (Combinator::Seq(a, b), c) => Combinator::seq(*a, Combinator::seq(*b, c)),
            (a, b) => Combinator::Seq(Box::new(a), Box::new(b)),
        }
    }
    pub const fn call(function: FunctionId) -> Self {
        Combinator::Call(function)
    }
    pub fn guard(fact: u32, row: Combinator) -> Self {
        Combinator::Guard { fact, row: Box::new(row) }
    }
    pub fn kernel(trip: u32, trips: u64, body: Combinator) -> Self {
        Combinator::Kernel { trip, trips, body: Box::new(body) }
    }

    /// The cost of running this combinator once, from the one row table: additive along `seq`.
    pub fn cost(&self, table: &impl RowTable) -> Cost {
        match self {
            Combinator::Id => Cost::ZERO,
            Combinator::Leaf(row) => table.cost(*row),
            Combinator::Seq(a, b) => a.cost(table) + b.cost(table),
            Combinator::Guard { fact, row } => table.guard_cost(*fact) + row.cost(table),
            Combinator::Kernel { trips, body, .. } => body.cost(table).times(*trips),
            Combinator::Call(_) => table.call_cost(),
        }
    }

    /// The ordered trace of this combinator: its steps in the order they run. `seq` concatenates; a guard's exit comes
    /// before its row; a kernel is one loop step over its body's summary; a call is one opaque step.
    pub fn trace(&self, table: &impl RowTable) -> Trace {
        match self {
            Combinator::Id => Trace::pure(),
            Combinator::Leaf(row) => Trace::of(Step::Atom(table.effects(*row))),
            Combinator::Seq(a, b) => a.trace(table).then(b.trace(table)),
            Combinator::Guard { row, .. } => Trace::of(Step::Atom(Effects::MAY_EXIT)).then(row.trace(table)),
            Combinator::Kernel { body, .. } => {
                Trace::of(Step::Loop(body.trace(table).summary().union(Effects::CONTROL)))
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
            Combinator::Seq(a, b) => {
                a.rows(out);
                b.rows(out);
            }
            Combinator::Guard { row, .. } => row.rows(out),
            Combinator::Kernel { body, .. } => body.rows(out),
        }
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
    fn cost_and_effects_add_along_composition() {
        let fused = Combinator::seq(leaf(1), leaf(3));
        assert_eq!(fused.cost(&Table), Cost::ir(4));
        assert_eq!(fused.effects(&Table), Effects::WRITES_HEAP);
        let quick = Combinator::guard(9, fused.clone());
        assert_eq!(quick.cost(&Table), Cost::ir(6));
        assert!(quick.effects(&Table).contains(Effects::MAY_EXIT));
        let loop_ = Combinator::kernel(0, 10, fused);
        assert_eq!(loop_.cost(&Table), Cost::ir(40));
        let mut rows = Vec::new();
        loop_.rows(&mut rows);
        assert_eq!(rows, vec![RowRef::new(1, 0), RowRef::new(3, 0)]);
    }
}
