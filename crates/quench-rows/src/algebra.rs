//! Tiers as functors over the combinators. An `Algebra` gives an image for each row and for each composition form
//! (`id`, `seq`, `guard`, `kernel`, `call`). `map` folds a combinator term through it, so composition is mapped by
//! `map` itself and an algebra defines only the images of the generators. The cost and the trace of a combinator are
//! its two algebras; a tier that composes rows is another, and it cannot restate how rows compose.

use crate::combinator::Combinator;
use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};
use crate::trace::{Step, Trace};
use crate::{Cost, Effects};

/// The images of the row algebra's generators and composition forms.
pub trait Algebra {
    type Code;
    /// The image of one staged row.
    fn row(&mut self, row: RowRef) -> Self::Code;
    /// The image of `Id`, the unit of `seq`.
    fn id(&mut self) -> Self::Code;
    /// The image of `first`, then `then`.
    fn seq(&mut self, first: Self::Code, then: Self::Code) -> Self::Code;
    fn guard(&mut self, fact: u32, body: Self::Code) -> Self::Code;
    fn kernel(&mut self, trip: u32, trips: u64, body: Self::Code) -> Self::Code;
    fn call(&mut self, function: FunctionId) -> Self::Code;
}

/// The functor's action on a term: the image of `term`, built bottom-up through the algebra.
pub fn map<A: Algebra>(algebra: &mut A, term: &Combinator) -> A::Code {
    match term {
        Combinator::Id => algebra.id(),
        Combinator::Leaf(row) => algebra.row(*row),
        Combinator::Run(rows) => {
            let unit = algebra.id();
            rows.iter().fold(unit, |code, row| {
                let next = algebra.row(*row);
                algebra.seq(code, next)
            })
        }
        Combinator::Seq(first, then) => {
            let first = map(algebra, first);
            let then = map(algebra, then);
            algebra.seq(first, then)
        }
        Combinator::Guard { fact, row } => {
            let body = map(algebra, row);
            algebra.guard(*fact, body)
        }
        Combinator::Kernel { trip, trips, body } => {
            let body = map(algebra, body);
            algebra.kernel(*trip, *trips, body)
        }
        Combinator::Call(function) => algebra.call(*function),
    }
}

/// The effects of a call alone: control, a throw, and any heap access the callee may make.
const CALL_EFFECTS: Effects =
    Effects::CONTROL.union(Effects::MAY_THROW).union(Effects::READS_HEAP).union(Effects::WRITES_HEAP);

/// The cost tier: the cost of running a term once, additive along `seq`.
pub struct CostOf<'a, T: RowTable>(pub &'a T);

impl<T: RowTable> Algebra for CostOf<'_, T> {
    type Code = Cost;
    fn row(&mut self, row: RowRef) -> Cost {
        self.0.cost(row)
    }
    fn id(&mut self) -> Cost {
        Cost::ZERO
    }
    fn seq(&mut self, first: Cost, then: Cost) -> Cost {
        first + then
    }
    fn guard(&mut self, fact: u32, body: Cost) -> Cost {
        self.0.guard_cost(fact) + body
    }
    fn kernel(&mut self, _trip: u32, trips: u64, body: Cost) -> Cost {
        body.times(trips)
    }
    fn call(&mut self, _function: FunctionId) -> Cost {
        self.0.call_cost()
    }
}

/// The ordered trace tier: the steps a term runs, in order. `seq` concatenates; a loop is one summary step.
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
    fn guard(&mut self, _fact: u32, body: Trace) -> Trace {
        Trace::of(Step::Atom(Effects::MAY_EXIT)).then(body)
    }
    fn kernel(&mut self, _trip: u32, _trips: u64, body: Trace) -> Trace {
        Trace::of(Step::Loop(body.summary().union(Effects::CONTROL)))
    }
    fn call(&mut self, _function: FunctionId) -> Trace {
        Trace::of(Step::Opaque(CALL_EFFECTS))
    }
}
