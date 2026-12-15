//! The one fold over the reached rows of a closed program's solve: a catamorphism over the solved IR. A post-solve
//! analysis that reads each reached row is a `RowAlgebra` plugged into `fold_forward`; it never decodes an instruction
//! itself. The fold decodes each row's instruction once, with its call form (`Invocation::of`), and hands the algebra
//! the row's facts (`RowAt`).

use crate::bytecode::WideInstruction;
use crate::staged::Invocation;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{Effect, Snapshot};
use crate::staged::program_set::ProgramSet;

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

/// An analysis over the reached rows. `row` folds one row into the accumulator: rows arrive in pc order within a body,
/// and bodies in solve order. The fold owns the decoding; an algebra reads only `RowAt`.
pub trait RowAlgebra {
    type Acc;
    fn row(&mut self, at: RowAt<'_>, acc: Self::Acc) -> Self::Acc;
}

/// Folds every reached row of every solved body into `acc`, with `algebra`.
pub fn fold_forward<A: RowAlgebra>(
    set: &ProgramSet<'_>,
    solved: &[Option<Solved>],
    algebra: &mut A,
    acc: A::Acc,
) -> A::Acc {
    solved
        .iter()
        .flatten()
        .fold(acc, |acc, body| fold_body(set, body, &mut *algebra, acc))
}

/// Folds the reached rows of one solved body into `acc`, with `algebra`. A row the solve did not reach is skipped.
pub fn fold_body<A: RowAlgebra>(set: &ProgramSet<'_>, body: &Solved, algebra: &mut A, acc: A::Acc) -> A::Acc {
    let rows = set.record(body.source).instructions().zip(&body.before).enumerate();
    rows.fold(acc, |acc, (pc, (instruction, row))| {
        let Some(before) = row else { return acc };
        let call = Invocation::of(instruction, set.context(body.source));
        let at = RowAt {
            function: body.source,
            pc,
            instruction,
            before,
            effect: before.effect,
            call,
        };
        algebra.row(at, acc)
    })
}
