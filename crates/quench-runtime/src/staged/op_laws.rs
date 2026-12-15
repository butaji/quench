//! The per-row laws, generated over the opcode catalog: every opcode with a staged row gets each law with no edit
//! here. A new opcode is covered by its row alone.
//!
//! For each staged opcode and each sample frame (`frames`, two registers drawn from `samples`):
//! 1. Soundness: the row run over the abstract stage from `alpha(sigma)` contains the concrete result (`sound`).
//! 2. Effects: the effects the row runs over `alpha(sigma)` lie within `effects_of_op(op)`.
//! 3. Cost: `cost_of_op(op)` is finite.
use super::abstract_half::AbstractHalf;
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::{Abstract, AbstractValue};
use super::concrete::Concrete;
use super::effects::Effects;
use super::op_summary::{cost_of_op, effects_of_op};
use super::register_frame::{Frame, Step};
use super::sem_effects::EffectsStage;
use super::steps::run_op;
use super::test_frame::concrete;
use super::{DecodeContext, Operation};
use crate::Value;
use crate::bytecode::{Op, Register, WideInstruction};
use quench_rows::Ir;

/// The two registers every sample frame holds, and the third that repeats the first: a row reading one operand
/// and one reading two both see every pair.
const REGISTER_PAIR: usize = 2;

/// The sample words a register holds: int32 edges, binary64 edges (signed zero, NaN, infinities), and null.
fn samples() -> Vec<u64> {
    [
        Value::integer(0),
        Value::integer(1),
        Value::integer(-1),
        Value::integer(i32::MIN),
        Value::integer(i32::MAX),
        Value::number(0.5),
        Value::number(-0.0),
        Value::number(f64::NAN),
        Value::number(f64::INFINITY),
        Value::NULL,
    ]
    .map(Value::to_bits)
    .to_vec()
}

/// The sample frames: every pair of samples in the first two registers, the third repeating the first.
fn frames() -> Vec<Vec<u64>> {
    let words = samples();
    words
        .iter()
        .flat_map(|&a| words.iter().map(move |&b| vec![a, b, a]))
        .collect()
}

/// Every opcode the catalog gives a staged row, read from the catalog itself.
fn staged_ops() -> impl Iterator<Item = Op> {
    (0..Op::COUNT).filter_map(Op::from_index).filter(|op| op.staged().is_some())
}

/// The row of `op`, decoded as the summaries decode it, with operands naming registers 0 to 2.
fn row<W>(op: Op) -> Operation<W, ()> {
    let instruction = WideInstruction::new(op, 0, 1, REGISTER_PAIR as u16, 0);
    Operation::decode_projected(instruction, DecodeContext::EMPTY, (|| (), ()), false)
        .or_else(|| Operation::decode_lane(instruction))
        .unwrap_or_else(|| panic!("the staged row of {op:?} does not decode"))
}

/// The abstract frame `alpha(words)`: each register holds the constant word it holds concretely.
fn seeded<T: AbstractHalf>(stage: &mut T, words: &[u64]) -> AbstractFrame {
    let mut frame = AbstractFrame::new(words.len(), Slot::ANY);
    for (register, &bits) in words.iter().enumerate() {
        frame.write(stage, register as Register, AbstractValue::constant(bits), Slot::ANY.ty);
    }
    frame
}

/// Whether the abstract outcome `abstracted` is a sound approximation of the concrete outcome `concrete`. A
/// leave on the abstract side approximates anything; a concrete leave constrains nothing.
fn sound<C, D>(concrete: &Step<u64, C>, abstracted: &Step<AbstractValue, D>) -> bool {
    match concrete {
        Step::Unresolved => true,
        Step::Value(bits) => match abstracted {
            Step::Unresolved => true,
            Step::Value(value) => value.word.contains(*bits),
            Step::Control(_) => false,
        },
        Step::Control(_) => match abstracted {
            Step::Unresolved | Step::Control(_) => true,
            Step::Value(_) => false,
        },
    }
}

/// The concrete run of `op` over `words`, and the abstract run from `alpha(words)` are sound.
fn sound_on(op: Op, words: &[u64]) -> bool {
    let mut interpreter = Concrete::new(std::ptr::null());
    let concrete_outcome = run_op(row::<u64>(op), &mut interpreter, &mut concrete(words.to_vec(), None));
    let mut stage = Abstract::default();
    let mut frame = seeded(&mut stage, words);
    let abstract_outcome = run_op(row::<AbstractValue>(op), &mut stage, &mut frame);
    sound(&concrete_outcome, &abstract_outcome)
}

/// The effects the row of `op` runs over `alpha(words)`: the summary of its primitives on the abstract run.
fn recorded_effects(op: Op, words: &[u64]) -> Effects {
    let mut stage = EffectsStage::default();
    let mut frame = seeded(&mut stage, words);
    let _ = run_op(row::<AbstractValue>(op), &mut stage, &mut frame);
    stage.summary()
}

#[test]
fn the_catalog_has_staged_rows() {
    assert!(staged_ops().count() > 0, "the catalog names no staged row: the laws below would be vacuous");
}

#[test]
fn every_staged_row_is_sound_over_its_samples() {
    let frames = frames();
    let mut breaches = Vec::new();
    for op in staged_ops() {
        for words in &frames {
            if !sound_on(op, words) {
                breaches.push(format!("{op:?} over {words:x?}"));
            }
        }
    }
    assert!(breaches.is_empty(), "{} unsound rows:\n{}", breaches.len(), breaches.join("\n"));
}

#[test]
fn every_staged_row_runs_within_its_effects() {
    let frames = frames();
    let mut breaches = Vec::new();
    for op in staged_ops() {
        for words in &frames {
            let recorded = recorded_effects(op, words);
            if !effects_of_op(op).contains(recorded) {
                breaches.push(format!("{op:?} over {words:x?} records {recorded:?}"));
            }
        }
    }
    assert!(breaches.is_empty(), "{} effect breaches:\n{}", breaches.len(), breaches.join("\n"));
}

#[test]
fn every_staged_row_has_a_finite_cost() {
    let unbounded: Vec<Op> = staged_ops().filter(|&op| cost_of_op(op) == Ir::MAX).collect();
    assert!(unbounded.is_empty(), "unbounded cost for {unbounded:?}");
}
