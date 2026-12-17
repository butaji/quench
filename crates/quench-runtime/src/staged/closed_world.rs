//! The closed program's solve, sealed. `solve` runs the one abstract solve of a set of files, then the backward demand
//! fold over its reached rows (`demand::fold_all`), then proves what the closed lowering reads from it: each site's
//! placement (`lifetime::plans`) and the storage its fields, cells and elements keep (`StorageFacts`). The result, a `ClosedWorld`, answers through `proven` (one typed decision per query), `storage` and
//! `reached`. The raw stage, its solves and its frames never leave the solver.
use super::abstract_flow::Solved;
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_program::{Reduction, project_with, solve_modules, solve_set};
use super::abstract_stage::Abstract;
use super::demand;
use super::lifetime::{self, Plans};
use super::program_set::ProgramSet;
use super::proofs::{Proofs, RowFacts};
use super::storage_facts::StorageFacts;
use std::cell::RefCell;

/// A realm's starting stage: the host's globals the solve begins from. A realm is built here from a host and run only by
/// `solve`, so the lowering names a realm without ever holding the stage it becomes.
#[derive(Default)]
pub struct Stage(Abstract);

impl Stage {
    /// A realm whose global names are `names` (`Abstract::close_host`).
    pub fn closed_host(names: impl IntoIterator<Item = String>) -> Self {
        let mut stage = Abstract::default();
        stage.close_host(names);
        Self(stage)
    }

    /// A realm of a bare host, whose global object is named `alias` (`Abstract::bare_host`).
    pub fn bare_host(host: &impl crate::Host, alias: &'static str) -> Self {
        Self(Abstract::bare_host(host, alias))
    }
}

/// The facts stage the guided rows of the closed lowering run their abstract half on (`Guided::run`). `solve` makes the
/// one a program's lowering reads, through `ClosedWorld::facts`; the rows only borrow it.
pub struct Facts(RefCell<Abstract>);

impl Facts {
    /// A facts stage no solve has run on, for the guided rows' own tests (`quench-analysis-test`). The closed lowering
    /// never makes one: it borrows the solve's (`ClosedWorld::facts`).
    pub fn unsolved(stage: Stage) -> Self {
        Self(RefCell::new(stage.0))
    }

    /// The abstract stage the guided rows run on.
    pub(crate) fn cell(&self) -> &RefCell<Abstract> {
        &self.0
    }
}

/// The closed program's solve, sealed: its facts for the guided rows, each reached body's solve, the placement of each
/// site, and the storage every field, cell and element keeps.
pub struct ClosedWorld {
    facts: Facts,
    solved: Vec<Option<Solved>>,
    plans: Plans,
    storage: StorageFacts,
}

/// The one solve of the files of `set`, entered at `roots`: one file at its body, so its prefix facts hold, and several each
/// at its root, with each import read from its exporter (`solve_modules`). Then the backward demand of every body
/// (`demand::fold_all`), then the placements and the storage the solve proves. Refused where the storage is: a field whose
/// stores join no representation, or a capture no word holds.
pub fn solve(stage: Stage, set: &ProgramSet<'_>, roots: &[u32]) -> Result<ClosedWorld, String> {
    solve_with::<super::Concrete>(stage, set, roots)
}

/// The realm, proof queries and placement policy are independent of the
/// stage that evaluates a proven closed computation.
pub fn solve_with<R: Reduction>(stage: Stage, set: &ProgramSet<'_>, roots: &[u32]) -> Result<ClosedWorld, String> {
    let mut stage = stage.0;
    let mut solved = solve_roots::<R>(&mut stage, set, roots);
    demand::fold_all(set, &mut solved);
    let storage = StorageFacts::of(set, &stage, &solved)?;
    let plans = lifetime::plans(Some(set), &stage, &solved, &storage);
    Ok(ClosedWorld {
        facts: Facts(RefCell::new(stage)),
        solved,
        plans,
        storage,
    })
}

/// The solve of `roots`' files: a single file is entered at its body with every slot unknown, several each at its root.
/// Runs once per closed program, at setup.
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn solve_roots<R: Reduction>(stage: &mut Abstract, set: &ProgramSet<'_>, roots: &[u32]) -> Vec<Option<Solved>> {
    if let &[entry] = roots {
        let (program, local) = set.function(entry);
        // A file can enter through a nested function. Settle its register
        // layout before sizing the frame or recording any PC-indexed facts.
        // Unreached functions retain their lazy records.
        let root = program.lowered_function(local as usize);
        let frame = AbstractFrame::entry(root, Slot::ANY);
        // A single file has one local function space in every host realm.
        if set.programs().count() == 1 {
            return project_with::<R>(stage, program, set.context(entry), (local, frame));
        }
        return solve_set(stage, set, (entry, frame));
    }
    let files: Vec<u32> = (0..roots.len() as u32).collect();
    solve_modules(stage, set, &files)
}

impl ClosedWorld {
    /// Borrow only the immutable solve. Guided emission may still mutate the facts stage while reading the row.
    pub fn row(&self, function: u32, pc: usize) -> Option<RowFacts<'_>> {
        let body = self.solved.get(function as usize)?.as_ref()?;
        body.before.get(pc)?.as_ref().map(RowFacts::of)
    }

    /// One query of the solve's sealed facts. The view borrows the stage for the query alone, so the answer is an owned
    /// decision, never a borrow of the solve.
    pub fn proven<T>(&self, query: impl FnOnce(&Proofs<'_>) -> T) -> T {
        let stage = self.facts.cell().borrow();
        query(&Proofs::of(&stage, &self.solved, &self.plans, &self.storage))
    }

    /// The facts stage the guided rows run their abstract half on (`Guided::run`).
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// The storage the solve proves each field, cell and element keeps.
    pub fn storage(&self) -> &StorageFacts {
        &self.storage
    }

    /// The solve's index space includes specialized bodies beyond the lexical functions.
    pub fn summary_count(&self) -> usize {
        self.solved.len()
    }

    /// Whether the solve reaches global function `function`.
    pub fn reached(&self, function: u32) -> bool {
        self.solved.get(function as usize).is_some_and(Option::is_some)
    }
}
