//! ProgramStore: `runs(u)`, the one edge fact the tiers decide from.
//!
//! Each program keeps one column of run counts, indexed by unit (a function's index), and a
//! sparse one keyed by the loop headers actually reached by a back edge. Counting
//! happens at the edges that make a run: a function's activation (general or lane-resolved) and a
//! loop's view-less back edge. The tiers read the columns through `Vm::runs` and `promotion_due`;
//! no tier keeps a count of its own.

use super::*;
use crate::vm::tier_policy::{Depth, Unit, promotion_due};
use std::cell::Cell;

/// Counts one run of a unit, returning the count it now holds (saturating).
fn bump(runs: &Cell<u32>) -> u32 {
    let next = runs.get().saturating_add(1);
    runs.set(next);
    next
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

    /// Counts one run of `unit` of program `id`, returning the count it now holds.
    pub(crate) fn count_run(&self, id: ProgramId, unit: u32) -> u32 {
        self.entry(id)
            .and_then(|entry| entry.unit_runs.get(unit as usize))
            .map_or(0, bump)
    }

    /// Counts one entry of `function` of program `id` that the lane makes through a resolved
    /// target. A lane-served entry is an entry too, so it counts as `Vm::begin_activation` counts
    /// a general one: the root's runs are counted at its closure, and a Wasm function's by its tier.
    pub fn count_lane_entry(&self, id: ProgramId, function: u32) {
        let counted = function != crate::vm::ROOT_FUNCTION_ID
            && self.residual(id).is_some_and(|code| {
                code.kind != crate::bytecode::ProgramKind::Wasm
            });
        if counted {
            self.count_run(id, function);
        }
    }

    /// Only the interpreter's taken-jump edge can issue a counter key. No
    /// function needs to be loaded to enumerate possible loop headers.
    pub(in crate::vm) fn loop_back_edge_due(&self, id: ProgramId, edge: TakenBackEdge) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        let runs = bump(entry.loop_runs.borrow_mut().entry(edge).or_default());
        promotion_due(runs, Unit::Loop, Depth::Interpreter, Depth::Lane, self.tiers())
    }
}

impl crate::vm::Vm {
    /// The runs `unit` of `program` has made (`ProgramStore::runs`): the one query the tiers read.
    pub fn runs(&self, program: ProgramId, unit: u32) -> u32 {
        self.programs.runs(program, unit)
    }

    /// Promote on prior runs, then count this entry before binding registers. A tail call
    /// starts an activation even though it reuses its caller's storage. Without that entry
    /// a callee reached only by tail calls never warms up for lane dispatch.
    /// The root's runs are counted at its closure (`note_root_run`), and a
    /// Wasm function's by its tier (`note_wasm_root_entry`).
    pub(in crate::vm) fn begin_activation(&self, p: &ResidualProgram, id: u32) {
        self.promote_tier0_if_due(self.active.program, p, id);
        if id != crate::vm::ROOT_FUNCTION_ID && p.kind != crate::bytecode::ProgramKind::Wasm {
            self.programs.count_run(self.active.program, id);
        }
    }
}
