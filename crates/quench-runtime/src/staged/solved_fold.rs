//! The one fold over the reached rows of a closed program's solve: a catamorphism over the solved IR. A post-solve
//! analysis that reads each reached row is a `Semantics` (`quench_rows::interpret`) plugged into `fold_forward`; it
//! never decodes an instruction itself. The fold decodes each row's instruction once, with its call form
//! (`Invocation::of`), and presents the algebra the row's facts (`RowAt`) as the events of `interpret`.

use crate::bytecode::WideInstruction;
use crate::staged::Invocation;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{Access, Effect, Snapshot};
use crate::staged::program_set::ProgramSet;
use quench_rows::effects::{CallSig, EffectSet};
use quench_rows::interpret::{M, Semantics, interpret};
use quench_rows::{Effects, RowRef, Step};

/// One reached row of a solved body, as the fold presents it to an algebra.
pub struct RowAt<'a> {
    /// The global function whose body the row belongs to (`Solved::source`).
    pub function: u32,
    /// The row's program counter.
    pub pc: usize,
    /// The instruction at `pc`, in fixed-width form (`Function::instructions`).
    pub instruction: WideInstruction,
    /// The facts before the instruction runs.
    pub before: &'a Snapshot,
    /// The effect the solve recorded for the row (`before.effect`).
    pub effect: Option<Effect>,
    /// The call the instruction makes, decoded once by the fold; `None` where the instruction is no call.
    pub call: Option<Invocation>,
}

/// Folds every reached row of every solved body into `acc`, with `semantics`: each body is one `interpret`.
pub fn fold_forward<'a, S: Semantics<Event = RowAt<'a>>>(
    set: &'a ProgramSet<'_>,
    solved: &'a [Option<Solved>],
    semantics: &S,
    acc: S::State,
) -> S::State {
    solved.iter().flatten().fold(acc, |acc, body| fold_body(set, body, semantics, acc))
}

/// Folds the reached rows of one solved body into `acc`, with `semantics`. The body runs at its function's row
/// (`function_row`). A row the solve did not reach is skipped.
pub fn fold_body<'a, S: Semantics<Event = RowAt<'a>>>(
    set: &'a ProgramSet<'_>,
    body: &'a Solved,
    semantics: &S,
    acc: S::State,
) -> S::State {
    let row = function_row(body.source);
    interpret(&Signed(semantics), row, acc, events(set, body)).into_parts().0
}

/// The row a body's events run at: the function's index, split over the two halves of a `RowRef`.
fn function_row(function: u32) -> RowRef {
    RowRef::new((function >> 16) as u16, function as u16)
}

/// The reached rows of `body`, in pc order, each as the event the fold presents.
fn events<'a>(set: &'a ProgramSet<'_>, body: &'a Solved) -> impl Iterator<Item = RowAt<'a>> + 'a {
    let rows = set.record(body.source).instructions().zip(&body.before).enumerate();
    rows.filter_map(move |(pc, (instruction, row))| {
        let before = row.as_ref()?;
        Some(RowAt {
            function: body.source,
            pc,
            instruction,
            before,
            effect: before.effect,
            call: Invocation::of(instruction, set.context(body.source)),
        })
    })
}

/// The effect signature of a row, where the solve records one: a call's, a write's, or an abort's. A row with none
/// runs as `M::pure`.
fn signature(at: &RowAt<'_>) -> Option<Effects> {
    if at.call.is_some() {
        return Some(CallSig::EFFECTS);
    }
    match at.effect {
        Some(Effect::Abrupt) => Some(Effects::MAY_THROW),
        Some(
            Effect::Field { access: Access::Store(_), .. }
            | Effect::Element { write: Some(_), .. }
            | Effect::Environment { write: true, .. },
        ) => Some(Effects::WRITES_HEAP),
        _ => None,
    }
}

/// The algebra's semantics with each row's effect signature first, as one `Atom` step of the trace.
struct Signed<'s, S>(&'s S);

impl<'a, S: Semantics<Event = RowAt<'a>>> Semantics for Signed<'_, S> {
    type State = S::State;
    type Event = RowAt<'a>;

    fn step(&self, row: RowRef, state: S::State, event: RowAt<'a>) -> M<S::State> {
        let effects = signature(&event);
        let next = self.0.step(row, state, event);
        match effects {
            Some(effects) => M::emit(Step::Atom(effects), ()).bind(|()| next),
            None => next,
        }
    }
}
