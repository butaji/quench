//! The staged row each instruction of a block runs on the abstract frame (`abstract_flow.rs`'s
//! `Flow::run`): the operation it decodes to, or the allocation it makes, run by the abstract stage.
use super::Owner;
use crate::bytecode::WideInstruction;
use crate::staged::abstract_frame::{AbstractControl, AbstractFrame, Effect, Slot};
use crate::staged::abstract_stage::{Abstract, AbstractValue};
use crate::staged::abstract_word::AbstractCond;
use crate::staged::{DecodeContext, Frame, Operation, Step};

/// Runs the staged row of `instruction` on `frame`: the control it ends in, if any. An instruction
/// that returns its result (`split_return`) runs as the same operation, then returns the register
/// it wrote.
pub(super) fn step(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    code: &[WideInstruction],
    context: DecodeContext<'_>,
    owner: Owner<'_, '_>,
) -> Option<AbstractControl> {
    let (instruction, returning) = code[0].split_return();
    let control = row(stage, frame, (instruction, &code[1..]), context, owner);
    match returning {
        true => Some(AbstractControl::Return(instruction.result_register())),
        false => control,
    }
}

/// The control the staged row of `instruction` ends in. A row the stage cannot run defines any
/// word in every register the instruction writes, and a heap write it may have made reaches every
/// cell (`Abstract::escape`).
fn row(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    (instruction, following): (WideInstruction, &[WideInstruction]),
    context: DecodeContext<'_>,
    owner: Owner<'_, '_>,
) -> Option<AbstractControl> {
    // In a bare realm the primary result is defined even for zero results
    // (nil). Analyze that channel separately. Emit still needs the count
    // proof computed from all reachable effects after convergence.
    let discard = stage.bare.is_some() || stage.unobserved_return_count(frame.at.0);
    let operation = decoded((instruction, following), context, discard, owner);
    // A `super(...)` is realized by the flow, which resolves its parent (`abstract_calls::realize_super`).
    if let Some(site) = operation.as_ref().and_then(Operation::super_invocation) {
        frame.effect = Some(Effect::SuperCall(site));
        return None;
    }
    // Read the proof before an in-place operation overwrites its inputs.
    let reduction = match &operation {
        Some(Operation::Number(number)) => frame.exact_integer(*number).and_then(|proof| proof.reduction()),
        _ => None,
    };
    let mut run = |op| crate::staged::steps::run_op(op, stage, frame);
    let stepped = operation
        .map(&mut run)
        // An equality the Number relation leaves (a test of objects, `null`, a Boolean) is the
        // Equality row's, as a tier's equality row takes it.
        .filter(|step| !matches!(step, Step::Unresolved))
        .or_else(|| Operation::decode_equality(instruction).map(run));
    if matches!(stepped, Some(Step::Value(_))) && frame.effect.is_none() {
        frame.effect = reduction;
    }
    settle(stage, frame, instruction, stepped)
}

/// The control the step of `instruction` ends in: a conditional jump branches on what its step
/// proved, and an instruction no row ran is unknown (`unknown`).
fn settle(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    instruction: WideInstruction,
    stepped: Option<Step<AbstractValue, AbstractControl>>,
) -> Option<AbstractControl> {
    let conditional = instruction.op().control_flow_layout()
        == crate::bytecode::ControlFlowLayout::ConditionalJump;
    match stepped {
        Some(Step::Value(_)) if conditional => Some(AbstractControl::Branch(AbstractCond::False)),
        Some(Step::Control(AbstractControl::Jump)) if conditional => {
            Some(AbstractControl::Branch(AbstractCond::True))
        }
        Some(Step::Control(control)) => Some(control),
        // A row defines its registers itself; its word is the interpreter's to ignore too.
        Some(Step::Value(_)) => None,
        Some(Step::Unresolved) | None => {
            unknown(stage, frame, instruction);
            None
        }
    }
}

/// The effect of an instruction no row ran: what it reads is released (`Abstract::release`), what it writes
/// is any word, and the cells its effect row reaches (`Abstract::escape_by`).
#[cold]
pub(super) fn unknown(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    instruction: WideInstruction,
) {
    let read: Vec<Slot> = match crate::bytecode::unfold::read_registers(instruction) {
        Ok(registers) => registers
            .into_iter()
            .map(|register| frame.slot(register))
            .collect(),
        Err(_) => frame.slots.iter().copied().chain([frame.this]).collect(),
    };
    stage.release(read);
    for register in instruction.written_registers() {
        frame.write(stage, register, Slot::ANY.value, Slot::ANY.ty);
    }
    stage.escape_by(instruction.effect());
}

/// The staged operation of `instruction`, as the interpreter's plan decodes it (`FunctionPlan`): a
/// literal and a proved name read under the abstract stage's proof, which holds nothing; any other
/// under `context`; an instruction no row decodes, the allocation it makes of the instructions
/// `following` it, where it makes one.
pub(super) fn decoded(
    (instruction, following): (WideInstruction, &[WideInstruction]),
    context: DecodeContext<'_>,
    discard: bool,
    owner: Owner<'_, '_>,
) -> Option<Operation<AbstractValue, ()>> {
    let staged = Operation::decode_projected(instruction, context, (|| (), ()), discard);
    staged
        .or_else(|| {
            let (destination, allocation) =
                crate::staged::Allocation::decode(instruction, following)?;
            Some(Operation::Allocate {
                destination,
                allocation,
                proof: (),
            })
        })
        .map(|operation| match operation {
            Operation::Allocate {
                destination,
                allocation,
                proof,
            } => Operation::Allocate {
                destination,
                allocation: allocation.in_set(owner),
                proof,
            },
            other => other,
        })
}
