//! The solve of several files' roots as one closed world (`solve_modules`). Each root is entered once, with the
//! entry frame a single solve starts from. A root that imports another's cell reads the cell's start joined with
//! every store to it (`Scopes::slot`), so the solve is sound whatever order the roots run in.

use super::worklist::solve_worklist;
use super::{Calls, Readers};
use crate::bitset::BitSet;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{AbstractFrame, Slot};
use crate::staged::abstract_stage::Abstract;
use crate::staged::program_set::ProgramSet;

/// `solve` over the roots of the files `order` names (by file index, `ProgramSet::roots`), solved as one closed
/// world. Each named root is entered once with its own frame; the worklist then solves the entered roots lowest
/// global id first, so `order` does not fix the run order. Each body decodes under its own file's context
/// (`ProgramSet::context`), and each import reads its exporter's cell (`ProgramSet::with_links`).
#[cold]
pub fn solve_modules(stage: &mut Abstract, set: &ProgramSet<'_>, order: &[u32]) -> Vec<Option<Solved>> {
    let functions = set.function_count();
    let mut calls = Calls::new(functions, false);
    stage.bind_program(set);
    stage.readers.pending = BitSet::new(functions);
    for &file in order {
        let root = set.global(file as usize, 0);
        calls.enter(stage, set, root, root_frame(set, root));
    }
    let mut solved: Vec<Option<Solved>> = (0..functions).map(|_| None).collect();
    let (module, no_exports): (u32, &[u16]) = (set.global(0, 0), &[]);
    solve_worklist(stage, set, &mut calls, &mut solved, (module, no_exports));
    stage.readers = Readers::default();
    solved
}

/// The entry frame of root `root`: each register starts as the unknown word, as a single solve's entry does.
fn root_frame(set: &ProgramSet<'_>, root: u32) -> AbstractFrame {
    let function = set.record(root);
    let mut frame = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    frame.slots.fill(Slot::ANY);
    frame
}
