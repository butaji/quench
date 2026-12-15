//! The effects and cost of each opcode, as its staged row declares them. An opcode's row runs once over a summary
//! stage (`Summarized`) with a fresh abstract frame (`run_op`), and the summary it leaves is the opcode's. The tables
//! are built on first use. Only the opcodes with no staged row keep their declared effects by hand.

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

/// The effects of the opcodes with no staged row, which `run_op` cannot run.
const UNSTAGED_EFFECTS: [(Op, Effects); 4] = [
    (Op::Wide, Effects::PURE),
    (
        Op::WasmMemoryGrow,
        HEAP_READ.union(HEAP_WRITE).union(Effects::ALLOCATES),
    ),
    (
        Op::WasmUnreachable,
        Effects::MAY_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES),
    ),
    (Op::WasmSegmentDrop, HEAP_WRITE.union(Effects::ALLOCATES)),
];

static EFFECTS: OnceLock<[Effects; Op::COUNT]> = OnceLock::new();
static COSTS: OnceLock<[Ir; Op::COUNT]> = OnceLock::new();

/// What an opcode's row may do (`Effects`), memoized per opcode.
pub fn effects_of_op(op: Op) -> Effects {
    EFFECTS.get_or_init(|| op_table(effect_of))[op as usize]
}

/// What one execution of an opcode's row costs (`Ir`), memoized per opcode.
pub fn cost_of_op(op: Op) -> Ir {
    COSTS.get_or_init(|| op_table(summarize))[op as usize]
}

fn effect_of(op: Op) -> Effects {
    match UNSTAGED_EFFECTS.iter().find(|row| row.0 == op) {
        Some(row) => row.1,
        None => summarize(op),
    }
}

fn op_table<T>(summary: impl Fn(Op) -> T) -> [T; Op::COUNT] {
    std::array::from_fn(|index| {
        summary(Op::from_index(index).expect("an index below the opcode count is an opcode"))
    })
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
