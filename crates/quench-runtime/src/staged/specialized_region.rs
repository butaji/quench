//! A specialized region: one function's staged rows with the facts the one fact engine (the
//! abstract solve, `abstract_flow`) proved of every register before every instruction, each fact
//! with its binding time. The interpreter's views pick their rows from it, and the closed
//! projection lowers from the same facts, where a closed world makes every Stable fact Static.
//!
//! Binding times (the partial evaluator's division):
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
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::Abstract;
use crate::bytecode::Function;
use crate::typed_ir::Type;

/// When a fact of a region is known (module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BindingTime {
    Static,
    Stable,
    Dynamic,
}

/// One function's facts at every instruction, by binding time.
pub struct SpecializedRegion {
    /// The solve under no assumption: its facts are Static.
    proved: Solved,
    /// The solve that assumes counter steps do not overflow, where it assumed one: the facts it
    /// adds to `proved` are Stable.
    assumed: Option<Solved>,
}

impl SpecializedRegion {
    /// The open-world region of `function` (index `index` of its program), entered with any word
    /// in each register `entry_live` names and no value in the others (an instruction defines
    /// them before any reads them). With `speculate`, it takes Stable facts too.
    #[cold]
    pub fn solve_open(
        (function, index): (&Function, u32),
        context: DecodeContext<'_>,
        entry_live: &dyn Fn(usize) -> bool,
        speculate: bool,
    ) -> Self {
        let registers = usize::from(function.registers);
        let entry = || {
            let mut frame = AbstractFrame::new(registers, Slot::ANY);
            for (register, slot) in frame.slots.iter_mut().enumerate() {
                if entry_live(register) {
                    *slot = Slot::ANY;
                }
            }
            frame
        };
        let solve = |speculate| {
            abstract_flow::solve_open(
                &mut Abstract::open(speculate),
                function,
                context,
                (index, entry()),
            )
        };
        let assumed = solve(speculate);
        if assumed.speculated.is_empty() {
            return Self {
                proved: assumed,
                assumed: None,
            };
        }
        Self {
            proved: solve(false),
            assumed: Some(assumed),
        }
    }

    /// The instructions whose rows took the Stable assumption.
    pub fn speculated(&self) -> &[u32] {
        self.assumed
            .as_ref()
            .map_or(&[], |assumed| assumed.speculated.as_slice())
    }

    /// When `register` is known to hold an int32 before the instruction at `pc`: `Dynamic` where
    /// no solve proves it, or where no path reaches `pc` or defines the register there.
    pub fn int32(&self, pc: usize, register: usize) -> BindingTime {
        if holds_int32(&self.proved, pc, register) {
            return BindingTime::Static;
        }
        match &self.assumed {
            Some(assumed) if holds_int32(assumed, pc, register) => BindingTime::Stable,
            _ => BindingTime::Dynamic,
        }
    }

    /// Whether the solve reached the instruction at `pc`.
    pub fn reaches(&self, pc: usize) -> bool {
        self.assumed
            .as_ref()
            .unwrap_or(&self.proved)
            .before
            .get(pc)
            .is_some_and(Option::is_some)
    }
}

/// Whether `solved` proves `register` an int32 before the instruction at `pc`. A register no path
/// defined (`Type::NEVER`) holds nothing to read.
fn holds_int32(solved: &Solved, pc: usize, register: usize) -> bool {
    solved
        .before
        .get(pc)
        .and_then(Option::as_ref)
        .and_then(|frame| frame.slots.get(register))
        .is_some_and(|slot| slot.ty != Type::NEVER && slot.ty.is_subtype(Type::INT32))
}
