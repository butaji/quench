//! A Date of the program as its time value: the solve proves a Date record holds only its time value, which every
//! conversion of it to a Number reads (`Abstract::dates`), so the build keeps no record for it: wherever the
//! program holds the Date, its home holds the Number, and `new Date()` is the time value the clock edge reads. The
//! rows then read each Date as the Number its conversion is. A Date read any other way (its identity, its string,
//! a property) is refused, as the time value alone does not hold that.
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{ImmediateRole, WideInstruction};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{DecodeContext, Operation};
use quench_runtime::typed_ir::Type;
use quench_runtime::vm::operations::binary_operator as op;
use std::collections::HashMap;

/// The solve as the build reads it, each Date its time value, and why each instruction that reads a Date other
/// than as its time value refuses, by (function, pc).
pub(super) struct Viewed {
    pub(super) solved: Vec<Option<Solved>>,
    pub(super) refused: HashMap<(u32, usize), String>,
}

/// `solved` with each Date slot its time value's.
pub(super) fn view(
    stage: &Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    solved: &[Option<Solved>],
) -> Viewed {
    let mut refused = HashMap::new();
    let solved = solved
        .iter()
        .enumerate()
        .map(|(index, solve)| {
            let solve = solve.as_ref()?;
            for (pc, instruction) in program.function(index).instructions().enumerate() {
                let Some(Some(before)) = solve.before.get(pc) else { continue };
                if let Some(why) = misread(stage, context, instruction, before) {
                    refused.insert((index as u32, pc), why);
                }
            }
            let frame = |frame: &Option<AbstractFrame>| frame.as_ref().map(|frame| timed(stage, frame));
            Some(Solved {
                entries: solve.entries.iter().map(frame).collect(),
                before: solve.before.iter().map(frame).collect(),
                returned: time_value(stage, solve.returned),
                ..solve.clone()
            })
        })
        .collect();
    Viewed { solved, refused }
}

/// `slot` as the build holds it: a Date's time value, a Number.
fn time_value(stage: &Abstract, slot: Slot) -> Slot {
    match stage.dates(slot) {
        true => Slot::of_type(Type::NUMBER),
        false => slot,
    }
}

fn timed(stage: &Abstract, frame: &AbstractFrame) -> AbstractFrame {
    let mut timed = frame.clone();
    for slot in &mut timed.slots {
        *slot = time_value(stage, *slot);
    }
    timed.this = time_value(stage, timed.this);
    timed
}

/// Why `instruction` refuses where it reads a Date as other than its time value: anything but a move of it or an
/// operator that converts it to a Number.
fn misread(
    stage: &Abstract,
    context: DecodeContext<'_>,
    instruction: WideInstruction,
    before: &AbstractFrame,
) -> Option<String> {
    let (instruction, _) = instruction.split_return();
    let reads = quench_runtime::bytecode::unfold::read_registers(instruction).unwrap_or_else(|named| named);
    let dated = reads
        .iter()
        .any(|&register| before.slots.get(usize::from(register)).is_some_and(|slot| stage.dates(*slot)));
    if !dated || moves(context, instruction) || converts(instruction) {
        return None;
    }
    Some(format!("a Date read as other than its time value ({:?})", instruction.op()))
}

/// Whether `instruction` moves a value between registers and locals.
fn moves(context: DecodeContext<'_>, instruction: WideInstruction) -> bool {
    matches!(
        Operation::<(), ()>::decode(instruction, context),
        Some(
            Operation::Move { .. }
                | Operation::LoadLocalPlain { .. }
                | Operation::StoreLocalPlain { .. }
                | Operation::InitializeLocal { .. }
        )
    )
}

/// Whether `instruction` is a binary operator that converts an object operand to a Number: a relation, an
/// arithmetic operator but `+` (whose conversion of a Date is its string), or a bitwise one. The equalities read
/// identity.
fn converts(instruction: WideInstruction) -> bool {
    instruction.op().immediate_role() == ImmediateRole::BinaryOperator
        && matches!(
            instruction.binary_operator(),
            op::LessThan..=op::GreaterEqualThan | op::Subtraction..=op::Remainder | op::ShiftLeft..=op::BitwiseAnd
        )
}
