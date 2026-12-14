//! The facts of a specialized region (`vm::SpecializedRegion`, the executable residual): what the
//! one fact engine (the abstract solve, `abstract_flow`) proved of every register before every
//! instruction of one function's staged rows, each fact with its binding time
//! (`typed_ir::BindingTime`). The interpreter's views pick their rows from it, and the closed
//! projection lowers from the same facts, where a closed world makes every Stable fact Static.
//!
//! The binding times these facts take (the partial evaluator's division):
//! - `Static`: proved by the rows alone, resolved while the view is derived.
//! - `Stable`: proved under an assumption the runtime watches (a counter step does not overflow
//!   int32), folded under that dependency and retired when it breaks
//!   (`Vm::retire_int_speculation`), after which the original rows run.
//! - `Dynamic`: not proved; the rows run as written.
//!
//! A fact is Stable where the solve that takes the assumption proves it and the solve that does
//! not take it does not: the two solves of one engine, not two analyses.

use super::DecodeContext;
use super::abstract_flow::{self, Solved};
use super::int32_facts::Int32Facts;
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::Abstract;
use crate::bytecode::{Function, WideInstruction};
use crate::typed_ir::BindingTime;

/// One function's facts at every instruction, by binding time. It keeps each solve's int32 bits
/// only: the solves' frames are dropped as each returns.
pub struct RegionFacts {
    /// The solve under no assumption: its facts are Static.
    proved: Int32Facts,
    /// The solve that assumes counter steps do not overflow, where it assumed one: the facts it
    /// adds to `proved` are Stable, and the instructions whose rows took the assumption.
    assumed: Option<(Int32Facts, Vec<u32>)>,
}

impl RegionFacts {
    /// The open solve starts every register unknown until a staged row defines it.
    /// Both solves borrow the same instructions the interpreter has already decoded.
    #[cold]
    pub fn solve_open(
        (function, index): (&Function, u32),
        context: DecodeContext<'_>,
        decoded: &[WideInstruction],
        speculate: bool,
    ) -> Self {
        let entry = || AbstractFrame::new(usize::from(function.registers), Slot::ANY);
        let solve = |speculate| {
            abstract_flow::solve_open(
                &mut Abstract::open(speculate),
                function,
                decoded,
                context,
                (index, entry()),
            )
        };
        let Solved { int32, speculated, .. } = solve(speculate);
        if speculated.is_empty() {
            return Self { proved: int32, assumed: None };
        }
        Self {
            proved: solve(false).int32,
            assumed: Some((int32, speculated)),
        }
    }

    /// The instructions whose rows took the Stable assumption.
    pub fn speculated(&self) -> &[u32] {
        self.assumed
            .as_ref()
            .map_or(&[], |(_, speculated)| speculated.as_slice())
    }

    /// When `register` is known to hold an int32 before the instruction at `pc`: `Dynamic` where
    /// no solve proves it, or where no path reaches `pc` or defines the register there.
    pub fn int32(&self, pc: usize, register: usize) -> BindingTime {
        if self.proved.holds(pc, register) {
            return BindingTime::Static;
        }
        match &self.assumed {
            Some((assumed, _)) if assumed.holds(pc, register) => BindingTime::Stable,
            _ => BindingTime::Dynamic,
        }
    }

    /// Whether the solve reached the instruction at `pc`.
    pub fn reaches(&self, pc: usize) -> bool {
        self.assumed
            .as_ref()
            .map_or(&self.proved, |(assumed, _)| assumed)
            .reaches(pc)
    }
}
