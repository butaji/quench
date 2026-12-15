//! Run an opcode's staged row on its first request. The two projections
//! share a traversal and a lifetime. Unused rows need no abstract frames.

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

type RowSummary = (Effects, Ir);

static SUMMARIES: [OnceLock<RowSummary>; Op::COUNT] = [const { OnceLock::new() }; Op::COUNT];

fn summary(op: Op) -> RowSummary {
    *SUMMARIES[op as usize].get_or_init(|| {
        let (effects, cost) = summarize::<RowSummary>(op);
        (declared_effects(op, effects), cost)
    })
}

/// Operations without a staged row have explicit effects. Their costs
/// still follow the same decode and unknown rules as every other opcode.
fn declared_effects(op: Op, inferred: Effects) -> Effects {
    match op {
        Op::Wide => Effects::PURE,
        Op::WasmMemoryGrow => HEAP_READ.union(HEAP_WRITE).union(Effects::ALLOCATES),
        Op::WasmUnreachable => Effects::MAY_THROW
            .union(Effects::CONTROL)
            .union(Effects::ALLOCATES),
        Op::WasmSegmentDrop => HEAP_WRITE.union(Effects::ALLOCATES),
        _ => inferred,
    }
}

pub fn effects_of_op(op: Op) -> Effects {
    summary(op).0
}

pub fn cost_of_op(op: Op) -> Ir {
    summary(op).1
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
