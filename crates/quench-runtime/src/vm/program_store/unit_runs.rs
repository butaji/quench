//! ProgramStore: `runs(u)`, the one edge fact the tiers decide from.
//!
//! Each program keeps one column of run counts, indexed by unit (a function's index). Counting
//! happens at the edges that make a run: a unit's entry and its loop's back edges. The tiers read
//! the column through `Vm::runs` and `promotion_due`; no tier keeps a count of its own.

use super::*;
use crate::vm::tier_policy::WARMUP_RUNS;
use std::cell::Cell;

/// Whether `unit` has run enough times to promote. The threshold is the fixed `WARMUP_RUNS`
/// for now. The JIT thread replaces this body with the ski-rental formula
/// (`R* = ((1+p)c_k + λm_k)/(e_d − e_k)`); its costs come from the `CostTable`, not from here.
pub(super) fn promotion_due(runs: u32, _unit: u32) -> bool {
    runs >= u32::from(WARMUP_RUNS)
}

/// Counts one run of `unit` toward promotion, held at the promotion threshold; true once the
/// unit's runs are due. A run that finds the count due is not counted.
pub(super) fn deferred_run_completes(runs: &Cell<u32>, unit: u32) -> bool {
    let held = runs.get();
    if promotion_due(held, unit) {
        return true;
    }
    runs.set(held + 1);
    false
}

/// A fresh run-count column of `len` units, all zero.
pub(super) fn unit_run_counts(len: usize) -> Vec<Cell<u32>> {
    vec![Cell::new(0); len]
}

impl ProgramStore {
    /// The runs `unit` of program `id` has made, as the counted edges saw them; zero for a unit
    /// the program does not hold.
    pub fn runs(&self, id: ProgramId, unit: u32) -> u32 {
        self.entry(id)
            .and_then(|entry| entry.unit_runs.get(unit as usize))
            .map_or(0, Cell::get)
    }
}

impl crate::vm::Vm {
    /// The runs `unit` of `program` has made (`ProgramStore::runs`): the one query the tiers read.
    pub fn runs(&self, program: ProgramId, unit: u32) -> u32 {
        self.programs.runs(program, unit)
    }
}
