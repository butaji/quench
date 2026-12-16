//! Tiers as functors over the combinators. An `Algebra` gives an image for each row and for each composition form
//! (`id`, `seq`, `leave`, `branch`, `loop_`, `call`). `map` folds a combinator term through it, so composition is mapped
//! by `map` itself and an algebra defines only the images of the generators. The cost and the trace of a combinator are
//! its two algebras; a tier that composes rows is another, and it cannot restate how rows compose.

use crate::combinator::{Combinator, Test, Trip};
use crate::effects::{CallSig, EffectSet};
use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};
use crate::trace::{Step, Trace};
use crate::{Effects, Ir, Lattice, cost::Runs};

/// The images of the row algebra's generators and composition forms.
pub trait Algebra {
    type Code;
    /// The image of one staged row.
    fn row(&mut self, row: RowRef) -> Self::Code;
    /// Fold a straight block directly from its producer. An implementation may
    /// fuse this fold if it preserves the image of each prefix.
    fn run(&mut self, rows: impl Iterator<Item = RowRef>) -> Self::Code
    where
        Self: Sized,
    {
        rows.fold(self.id(), |code, row| {
            let next = self.row(row);
            self.seq(code, next)
        })
    }
    /// The image of `Id`, the unit of `seq`.
    fn id(&mut self) -> Self::Code;
    /// The image of `first`, then `then`.
    fn seq(&mut self, first: Self::Code, then: Self::Code) -> Self::Code;
    /// The image of `Leave`: the residual's exit, which runs nothing.
    fn leave(&mut self) -> Self::Code;
    /// The image of `taken` where `test` holds, else `other`.
    fn branch(&mut self, test: Test, taken: Self::Code, other: Self::Code) -> Self::Code;
    fn loop_(&mut self, trip: Trip, body: Self::Code) -> Self::Code;
    fn call(&mut self, function: FunctionId) -> Self::Code;
}

/// The functor's action on a term: the image of `term`, built bottom-up through the algebra.
pub fn map<A: Algebra>(algebra: &mut A, term: &Combinator) -> A::Code {
    match term {
        Combinator::Id => algebra.id(),
        Combinator::Leaf(row) => algebra.row(*row),
        Combinator::Run(rows) => algebra.run(rows.iter().copied()),
        Combinator::Seq(first, then) => {
            let first = map(algebra, first);
            let then = map(algebra, then);
            algebra.seq(first, then)
        }
        Combinator::Leave => algebra.leave(),
        Combinator::Branch { test, taken, other } => {
            let taken = map(algebra, taken);
            let other = map(algebra, other);
            algebra.branch(*test, taken, other)
        }
        Combinator::Loop { trip, body } => {
            let body = map(algebra, body);
            algebra.loop_(*trip, body)
        }
        Combinator::Call(function) => algebra.call(*function),
    }
}

/// The effects of a call alone, as its type: `CallSig`.
const CALL_EFFECTS: Effects = CallSig::EFFECTS;

/// The cost tier: the cost of running a term once, additive along `seq`. A branch is its test and its dearer arm.
pub struct CostOf<'a, T: RowTable>(pub &'a T);

impl<T: RowTable> CostOf<'_, T> {
    fn test(&self, test: Test) -> Ir {
        match test {
            Test::Pure => Ir::ZERO,
            Test::Fact(fact) => self.0.guard_cost(fact),
        }
    }
}

impl<T: RowTable> Algebra for CostOf<'_, T> {
    type Code = Ir;
    fn row(&mut self, row: RowRef) -> Ir {
        self.0.cost(row)
    }
    fn id(&mut self) -> Ir {
        Ir::ZERO
    }
    fn seq(&mut self, first: Ir, then: Ir) -> Ir {
        first + then
    }
    fn leave(&mut self) -> Ir {
        Ir::ZERO
    }
    fn branch(&mut self, test: Test, taken: Ir, other: Ir) -> Ir {
        self.test(test) + taken.max(other)
    }
    fn loop_(&mut self, trip: Trip, body: Ir) -> Ir {
        body * Runs::measured(trip.estimate())
    }
    fn call(&mut self, _function: FunctionId) -> Ir {
        self.0.call_cost()
    }
}

/// The ordered trace tier: the steps a term runs, in order. `seq` concatenates; a loop is one summary step. A guard's
/// miss is its test's step, so the path that stays keeps its order; any other branch summarizes its arms.
pub struct TraceOf<'a, T: RowTable>(pub &'a T);

impl<T: RowTable> Algebra for TraceOf<'_, T> {
    type Code = Trace;
    fn row(&mut self, row: RowRef) -> Trace {
        Trace::of(Step::Atom(self.0.effects(row)))
    }
    fn id(&mut self) -> Trace {
        Trace::pure()
    }
    fn seq(&mut self, first: Trace, then: Trace) -> Trace {
        first.then(then)
    }
    fn leave(&mut self) -> Trace {
        Trace::pure()
    }
    fn branch(&mut self, test: Test, taken: Trace, other: Trace) -> Trace {
        let other_pure = other.summary().is_pure();
        let head = match test {
            Test::Pure => Trace::pure(),
            Test::Fact(_) => Trace::of(Step::Atom(Effects::MAY_EXIT)),
        };
        let arms = match test {
            Test::Fact(_) if other_pure => taken,
            Test::Pure if other_pure && taken.summary().is_pure() => Trace::pure(),
            Test::Pure | Test::Fact(_) => Trace::of(Step::Branch(taken.summary() | other.summary())),
        };
        head.then(arms)
    }
    fn loop_(&mut self, _trip: Trip, body: Trace) -> Trace {
        Trace::of(Step::Loop(body.summary().join(Effects::CONTROL)))
    }
    fn call(&mut self, _function: FunctionId) -> Trace {
        Trace::of(Step::Opaque(CALL_EFFECTS))
    }
}
