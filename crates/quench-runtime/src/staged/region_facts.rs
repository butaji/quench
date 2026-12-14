//! The facts of a specialized region (`vm::SpecializedRegion`, the executable residual): what the
//! one fact engine (the abstract solve, `abstract_flow`) proved of every register before every
//! instruction of one function's staged rows, each fact typed by its binding time
//! (`quench_rows::binding`). The interpreter's views pick their rows from it, and the closed
//! projection lowers from the same facts, where a closed world makes every Stable fact Static.
//!
//! The binding times these facts take (the partial evaluator's division):
//! - `Static`: proved by the rows alone. It is lifted to a `Stable` on `PROGRAM_TEXT`, which never
//!   changes, so every folded fact carries a stamp.
//! - `Stable`: proved under an assumption the runtime watches (a counter step does not overflow
//!   int32), folded under `OPERAND_KINDS` at the generation the solve ran at, and retired when it
//!   breaks (`Vm::retire_int_speculation`), after which the original rows run.
//! - `Dyn`: not proved; the rows run as written. It is `None`: there is no value to fold.
//!
//! A fact is Stable where the solve that takes the assumption proves it and the solve that does
//! not take it does not: the two solves of one engine, not two analyses.

use super::DecodeContext;
use super::abstract_flow::{Body, Solved};
use super::int32_facts::Int32Facts;
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::Abstract;
use super::lifetime::{self, PlacementColumns};
use crate::bytecode::{Function, WideInstruction};
use crate::code_dependencies::readers;
use quench_rows::registry::Registry;
use quench_rows::{Dep, Generation, Global, Static, Stable};

/// The subject of an int32 fact: a register holds an int32 before an instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Int32Holds;

/// What a fact read from the program text rests on: it never changes.
pub const PROGRAM_TEXT: Dep = Dep::global(Global::ProgramText);
/// What a fact the solver's speculative operand kinds proved rests on (`Stable` facts).
pub const OPERAND_KINDS: Dep = Dep::global(Global::OperandKinds);

/// One function's facts at every instruction, by binding time. It keeps each solve's int32 bits
/// only: the solves' frames are dropped as each returns.
pub struct RegionFacts {
    /// The solve under no assumption: its facts are Static.
    proved: Int32Facts,
    /// The generation of `OPERAND_KINDS` when the solve ran: the stamp its Stable facts carry.
    operand_kinds: Generation,
    /// The solve that assumes counter steps do not overflow, where it assumed one: the facts it
    /// adds to `proved` are Stable, and the instructions whose rows took the assumption.
    assumed: Option<(Int32Facts, Vec<u32>)>,
}

impl RegionFacts {
    /// The open solve starts every register unknown until a staged row defines it.
    /// Both solves borrow the same instructions the interpreter has already decoded. The placement columns are
    /// the non-speculative solve's: a placement must not depend on speculated operand kinds. A solve that took no
    /// assumption is that solve already.
    #[cold]
    pub fn solve_open(
        (function, index): (&Function, u32),
        context: DecodeContext<'_>,
        decoded: &[WideInstruction],
        speculate: bool,
    ) -> (Self, PlacementColumns) {
        let body = Body::new(function, context, decoded.into());
        let solve = |speculate| {
            let entry = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
            let mut stage = Abstract::open(speculate);
            let solved = body.solve(&mut stage, context, (index, entry), None);
            let columns = PlacementColumns::from_plans(&stage, &lifetime::plans(&stage, &[Some(solved.clone())]));
            (solved, columns)
        };
        let operand_kinds = readers::registry(|registry| registry.generation(OPERAND_KINDS));
        let (solved, columns) = solve(speculate);
        if solved.speculated.is_empty() {
            return (Self { proved: solved.int32, operand_kinds, assumed: None }, columns);
        }
        let (proved, columns) = solve(false);
        let region = Self {
            proved: proved.int32,
            operand_kinds,
            assumed: Some((solved.int32, solved.speculated)),
        };
        (region, columns)
    }

    /// The instructions whose rows took the Stable assumption.
    pub fn speculated(&self) -> &[u32] {
        self.assumed
            .as_ref()
            .map_or(&[], |(_, speculated)| speculated.as_slice())
    }

    /// The int32 fact of `register` before the instruction at `pc`, as a value folding may use:
    /// `Stable` on `PROGRAM_TEXT` where the rows prove it, `Stable` on `OPERAND_KINDS` where only
    /// the assumed solve does. `None` is `Dyn`: no solve proves it, or no path reaches `pc` or
    /// defines the register there.
    pub fn int32(&self, pc: usize, register: usize) -> Option<Stable<Int32Holds, Dep>> {
        if self.proved.holds(pc, register) {
            return Some(Stable::lift(Static::new(Int32Holds), PROGRAM_TEXT, Generation::INITIAL));
        }
        match &self.assumed {
            Some((assumed, _)) if assumed.holds(pc, register) => {
                Some(Stable::lift(Static::new(Int32Holds), OPERAND_KINDS, self.operand_kinds))
            }
            _ => None,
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
