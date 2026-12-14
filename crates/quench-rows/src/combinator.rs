//! Combinators: the only way to build a row out of rows. A fused pair is `seq`, a quickened form is `guard`, a loop
//! kernel is `kernel`; each carries the cost and effects of its parts, so fusion is specialize(compose(rows)) and
//! never a hand-written body.

use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};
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
    Kernel {
        trip: u32,
        trips: u64,
        body: Box<Combinator>,
    },
    /// A call of a program's function (`region::Program`): its cost and effects are its region's, which the projection
    /// that sees the whole program reads; alone it is a call's.
    Call(FunctionId),
}

impl Combinator {
    pub const fn id() -> Self {
        Combinator::Id
    }
    pub const fn leaf(row: RowRef) -> Self {
        Combinator::Leaf(row)
    }
    /// Sequential composition, normalized so `seq` is associative (right-nested) and `Id` is its unit.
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
        Combinator::Guard {
            fact,
            row: Box::new(row),
        }
    }
    pub fn kernel(trip: u32, trips: u64, body: Combinator) -> Self {
        Combinator::Kernel {
            trip,
            trips,
            body: Box::new(body),
        }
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

    /// The effects of this combinator: the union of its rows', plus the exit a guard may take.
    pub fn effects(&self, table: &impl RowTable) -> Effects {
        match self {
            Combinator::Id => Effects::PURE,
            Combinator::Leaf(row) => table.effects(*row),
            Combinator::Seq(a, b) => a.effects(table) | b.effects(table),
            Combinator::Guard { row, .. } => row.effects(table) | Effects::MAY_EXIT,
            Combinator::Kernel { body, .. } => body.effects(table) | Effects::CONTROL,
            Combinator::Call(_) => {
                Effects::CONTROL | Effects::MAY_THROW | Effects::READS_HEAP | Effects::WRITES_HEAP
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Table;
    impl RowTable for Table {
        fn cost(&self, row: RowRef) -> Cost {
            Cost::ir(u64::from(row.op))
        }
        fn effects(&self, row: RowRef) -> Effects {
            if row.op == 3 {
                Effects::WRITES_HEAP
            } else {
                Effects::PURE
            }
        }
        fn guard_cost(&self, _: u32) -> Cost {
            Cost::ir(2)
        }
        fn call_cost(&self) -> Cost {
            Cost::ir(10)
        }
    }

    fn leaf(op: u16) -> Combinator {
        Combinator::leaf(RowRef::new(op, 0))
    }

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
