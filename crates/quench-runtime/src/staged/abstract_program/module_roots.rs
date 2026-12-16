//! The solve of several files' roots as one closed world (`solve_modules`). Each root is a run-once entry
//! (`enter_once`), entered with the entry frame a single solve starts from. A root runs after the roots before it, so
//! it also starts with the one-instance cells those roots initialize on every normal exit (`seed_roots`). A root that
//! imports another's cell reads the cell's start joined with every store to it (`Scopes::slot`), so the solve is sound
//! whatever order the roots run in.

use super::worklist::solve_worklist;
use super::{Calls, Readers};
use crate::bitset::BitSet;
use crate::staged::abstract_bindings::{Stored, StoredFacts};
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{AbstractFrame, Slot};
use crate::staged::abstract_stage::Abstract;
use crate::staged::program_set::ProgramSet;

/// `solve` over the roots of the files `order` names (by file index, `ProgramSet::roots`), solved as one closed
/// world. Each named root is a run-once entry; a root is entered once the roots before it have returned, with the
/// cells they all initialized. Each body decodes under its own file's context (`ProgramSet::context`), and each
/// import reads its exporter's cell (`ProgramSet::with_links`).
#[cold]
pub fn solve_modules(stage: &mut Abstract, set: &ProgramSet<'_>, order: &[u32]) -> Vec<Option<Solved>> {
    let functions = set.function_count();
    let mut calls = Calls::new(functions, false);
    stage.bind_program(set);
    stage.readers.pending = BitSet::new(functions);
    let roots: Vec<u32> = order.iter().map(|&file| set.global(file as usize, 0)).collect();
    for &root in &roots {
        stage.enter_once(root);
    }
    let mut solved: Vec<Option<Solved>> = (0..functions).map(|_| None).collect();
    loop {
        solve_worklist(stage, set, &mut calls, &mut solved);
        seed_roots(stage, set, &mut calls, &roots);
        if !calls.dirty.is_empty() {
            continue;
        }
        // A root no earlier root's normal exit reaches (they all throw or never return) enters with no cell.
        let Some(&blocked) = roots.iter().find(|&&root| calls.entries[root as usize].is_none()) else {
            break;
        };
        enter_root(stage, set, &mut calls, blocked, StoredFacts::default());
    }
    stage.readers = Readers::default();
    solved
}

/// Enters each root with the cells every earlier root's normal exits share (`Calls::normal`). An earlier root that
/// has not returned normally yet adds nothing, so its cells are not assumed. The entry joins each seed it is given:
/// a seed that shrinks re-solves the root, so the last seed is the one that holds. Solve-time only.
#[cold]
fn seed_roots(stage: &mut Abstract, set: &ProgramSet<'_>, calls: &mut Calls, roots: &[u32]) {
    let mut shared: Option<StoredFacts> = None;
    for (index, &root) in roots.iter().enumerate() {
        match &shared {
            Some(facts) => enter_root(stage, set, calls, root, facts.clone()),
            None if index == 0 => enter_root(stage, set, calls, root, StoredFacts::default()),
            None => {}
        }
        if let Some(cells) = calls.normal[root as usize].as_ref() {
            shared = Some(meet(shared.take(), cells));
        }
    }
}

/// The one-instance cells `earlier` (`None`: no earlier root has returned) and `cells` both hold. Solve-time only.
#[cold]
fn meet(earlier: Option<StoredFacts>, cells: &StoredFacts) -> StoredFacts {
    let Some(mut facts) = earlier else {
        return cells.iter().copied().filter(|cell| matches!(cell, Stored::Binding(_))).collect();
    };
    facts.intersect(cells);
    facts
}

/// Joins the entry of `root` with the frame that starts it with the cells `seed` holds.
fn enter_root(stage: &mut Abstract, set: &ProgramSet<'_>, calls: &mut Calls, root: u32, seed: StoredFacts) {
    let mut frame = root_frame(set, root);
    frame.stored = seed;
    calls.enter(stage, set, root, frame);
}

/// The entry frame of root `root`: each register starts as the unknown word, as a single solve's entry does.
fn root_frame(set: &ProgramSet<'_>, root: u32) -> AbstractFrame {
    let function = set.record(root);
    let mut frame = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    frame.slots.fill(Slot::ANY);
    frame
}
