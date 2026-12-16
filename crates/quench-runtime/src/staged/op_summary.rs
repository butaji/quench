//! Project only the requested opcode and summary. Each cell holds the
//! result for the lifetime of the immutable row catalog. Inline the lookup,
//! but keep the effects interpreter in its defining crate. The separate cost
//! projection is only instantiated by builds that request it.

use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::AbstractValue;
use super::effects::{Effects, HEAP_READ, HEAP_WRITE};
use super::sem_fold::{Summarized, Summary};
use super::steps::run_op;
use super::{DecodeContext, Operation};
use crate::bytecode::{Op, WideInstruction};
use quench_rows::Ir;
use std::sync::OnceLock;

/// The registers a summary frame holds: the zero operands an opcode's row is decoded with name register 0 only.
const SUMMARY_REGISTERS: usize = 1;

struct Summaries<S>([OnceLock<S>; Op::COUNT]);

impl<S: Summary> Summaries<S> {
    #[cfg_attr(stencil_build, inline(always))]
    const fn empty() -> Self {
        Self([const { OnceLock::new() }; Op::COUNT])
    }

    #[inline]
    fn get(&self, op: Op, project: impl FnOnce(Op) -> S) -> S {
        *self.0[op as usize].get_or_init(|| project(op))
    }
}

/// Unstaged operations declare their effects independently of decoding.
#[inline]
pub fn effects_of_op(op: Op) -> Effects {
    static EFFECTS: Summaries<Effects> = Summaries::empty();
    EFFECTS.get(op, project_effects)
}

/// A miss runs the whole staged dispatch. Letting an inline closure instantiate
/// it in every consuming crate duplicates the interpreter even with one cache.
#[inline(never)]
fn project_effects(op: Op) -> Effects {
    match op {
        Op::Wide => Effects::PURE,
        Op::WasmMemoryGrow => HEAP_READ.union(HEAP_WRITE).union(Effects::ALLOCATES),
        Op::WasmUnreachable => Effects::MAY_THROW
            .union(Effects::CONTROL)
            .union(Effects::ALLOCATES),
        Op::WasmSegmentDrop => HEAP_WRITE.union(Effects::ALLOCATES),
        _ => summarize(op),
    }
}

/// The calibrated cost of one execution of this opcode's row.
#[inline]
pub fn cost_of_op(op: Op) -> Ir {
    static COSTS: Summaries<Ir> = Summaries::empty();
    COSTS.get(op, summarize)
}

/// The summary of an opcode's row, run over the zero instruction of its opcode. A row that does not decode with no
/// tier context (`Operation::decode_projected`, `decode_lane`) has no row to run, so its summary is `S::unknown()`:
/// bottom would claim the opcode is pure and free, which no undecoded row may claim.
fn summarize<S: Summary>(op: Op) -> S {
    let instruction = WideInstruction::new(op, 0, 0, 0, 0);
    let decoded: Option<Operation<AbstractValue, ()>> =
        Operation::decode_projected(instruction, DecodeContext::EMPTY, (|| (), ()), false)
            .or_else(|| Operation::decode_lane(instruction));
    let Some(operation) = decoded else {
        return S::unknown();
    };
    let mut stage = Summarized::<S>::default();
    let mut frame = AbstractFrame::new(SUMMARY_REGISTERS, Slot::ANY);
    run_op(operation, &mut stage, &mut frame);
    stage.summary()
}
