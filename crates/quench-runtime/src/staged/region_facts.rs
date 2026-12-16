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
//! not take it does not. A reactive view may retain that dependency for the whole group
//! when no consumer needs a separate proof that survives retirement.

use super::DecodeContext;
use super::abstract_flow::{Body, Open};
use super::int32_facts::{Demand, Int32Facts};
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::Abstract;
use super::lifetime::PlacementColumns;
use crate::bitset::BitSet;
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
    active: Int32Facts,
    basis: Basis,
}

/// A reactive group has no independent table. Only a split solve needs
/// to keep a second projection across retirement.
enum Basis {
    Static,
    Reactive(Generation),
    Split(Generation, Int32Facts),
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
        demand: Demand<'_>,
    ) -> (Self, PlacementColumns) {
        let mut body = Body::new(function, context, decoded.into());
        body.demand = demand;
        let reactive = matches!(demand, Demand::ReactiveOperands(_)) && !has_allocation(decoded);
        if reactive && function.handlers.is_empty() {
            body.select_operand_region();
        }
        let operand_kinds = readers::registry(|registry| registry.generation(OPERAND_KINDS));
        let (assumed, columns) = solve_once(&body, (function, index), context, speculate);
        if !assumed.speculated {
            return (Self { active: assumed.int32, basis: Basis::Static }, columns);
        }
        // A reactive operand group can keep the assumption on every proof.
        // Only independent consumers need to separate the static subset.
        let (basis, columns) = if reactive {
            (Basis::Reactive(operand_kinds), columns)
        } else {
            let (proved, columns) = solve_once(&body, (function, index), context, false);
            (Basis::Split(operand_kinds, proved.int32), columns)
        };
        (Self { active: assumed.int32, basis }, columns)
    }

    /// Whether either solve proved an int32 anywhere in this region.
    pub fn has_int32(&self) -> bool {
        !self.active.is_empty() || matches!(&self.basis, Basis::Split(_, facts) if !facts.is_empty())
    }

    /// Registers whose proofs retire together, including intermediate values.
    pub fn speculative_registers(&self, permitted: &BitSet) -> Option<BitSet> {
        let permanent = match &self.basis {
            Basis::Static => return None,
            Basis::Reactive(_) => None,
            Basis::Split(_, facts) => Some(facts),
        };
        Some(self.active.additional_registers(permanent, permitted))
    }

    /// The int32 fact of `register` before the instruction at `pc`, as a value folding may use:
    /// `Stable` on `PROGRAM_TEXT` where the rows prove it, `Stable` on `OPERAND_KINDS` where only
    /// the assumed solve supplies it, including proofs retired as a group. `None` is `Dyn`: no solve proves it, or no path reaches `pc` or
    /// defines the register there, or this view did not request it.
    pub fn int32(&self, pc: usize, register: usize) -> Option<Stable<Int32Holds, Dep>> {
        let permanent = || Stable::lift(Static::new(Int32Holds), PROGRAM_TEXT, Generation::INITIAL);
        let generation = match &self.basis {
            Basis::Static => return self.active.holds(pc, register).then(permanent),
            Basis::Split(_, facts) if facts.holds(pc, register) => return Some(permanent()),
            Basis::Reactive(generation) | Basis::Split(generation, _) => *generation,
        };
        self.active.holds(pc, register).then(|| Stable::lift(Static::new(Int32Holds), OPERAND_KINDS, generation))
    }

    /// Whether the solve reached the instruction at `pc`.
    pub fn reaches(&self, pc: usize) -> bool {
        self.active.reaches(pc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed_ir::IntRange;

    #[test]
    fn native_handoff_watches_exactly_the_permitted_stable_registers() {
        for width in [0, 1, 7, 63, 64, 65, 129] {
            let instruction = WideInstruction::new(crate::bytecode::Op::Return, 0, 0, 0, 0);
            let mut proved = Int32Facts::new(9, width, Demand::Frame);
            let mut assumed = proved.clone();
            let mut frame = AbstractFrame::new(width, Slot::ANY);
            for pc in 0..8 {
                for (offset, facts) in [(0, &mut proved), (1, &mut assumed)] {
                    for register in 0..width {
                        let known = (pc + register) % 3 == 0 || (offset == 1 && register % 2 == 0);
                        frame.slots[register] = if known {
                            Slot::of_ints(IntRange { min: 0, max: 1 })
                        } else {
                            Slot::ANY
                        };
                    }
                    facts.record(pc, &frame, instruction);
                }
            }
            let region = RegionFacts { active: proved, basis: Basis::Static };
            let allowed = BitSet::from_fn(width, |r| r % 5 != 3);
            assert!(region.speculative_registers(&allowed).is_none());
            let region = RegionFacts { active: assumed, basis: Basis::Split(Generation::INITIAL, region.active) };
            assert!(!region.reaches(8));
            let expected = BitSet::from_fn(width, |r| {
                allowed.contains(r) && (0..9).any(|pc| {
                    region.int32(pc, r).is_some_and(|fact| fact.dependency() == OPERAND_KINDS)
                })
            });
            assert_eq!(region.speculative_registers(&allowed).unwrap(), expected);
        }
    }
}

/// Check the whole text, including paths the assumption might have pruned.
/// A placement must never depend on the speculative solve's reachability.
pub fn has_allocation(code: &[WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, &instruction)| {
        instruction.op().allocates()
            || super::Allocation::decode(instruction, &code[pc + 1..]).is_some()
    })
}

/// One solve of `function`'s body from its entry at `index`, under `speculate`, with the placement
/// columns it leaves for a plain function (the interpreter's).
#[cfg_attr(stencil_build, inline(always))]
fn solve_once(
    body: &Body<'_>,
    (function, index): (&Function, u32),
    context: DecodeContext<'_>,
    speculate: bool,
) -> (Open, PlacementColumns) {
    let entry = AbstractFrame::entry(function, Slot::ANY);
    let mut stage = Abstract::open(speculate);
    let (open, solved) = body.solve_open(&mut stage, context, (index, entry));
    let columns = if !open.speculated && !function.kind.is_async() && !function.kind.is_generator() {
        PlacementColumns::for_interpreter(&stage, &[Some(solved)])
    } else {
        Default::default()
    };
    (open, columns)
}
