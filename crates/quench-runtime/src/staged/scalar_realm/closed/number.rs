//! Register-only numeric execution through the staged operation rows.

use crate::Value;
use crate::bytecode::{Operand, Register, WideInstruction};
use crate::staged::AllocationFrame;
use crate::staged::registers::{Inputs, Registers};
use crate::staged::{
    Arenas, ArithmeticMode, Comparison, Concrete, Domain, NumberOperation, Operation, Stage, Step,
    induction::RelationalAdd,
};

/// The scalar entry's next control decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Next,
    Jump,
    /// `true` selects the instruction's encoded jump target.
    Branch(bool),
    Return(u64),
}

/// A loop descriptor proven once while the closed entry is planned.
#[derive(Clone, Copy)]
pub(crate) struct RelationalPlan {
    recurrence: RelationalAdd,
    written: [Register; 2],
}

impl RelationalPlan {
    pub(crate) fn written_registers(&self) -> [Register; 2] {
        self.written
    }
}

struct ScalarInputs<'a> {
    constants: &'a [Value],
    truth_override: Option<bool>,
}

impl AllocationFrame<Concrete<Arenas>> for Registers<ScalarInputs<'_>> {}

impl Inputs<Concrete<Arenas>> for ScalarInputs<'_> {
    type Control = Control;

    fn constant(&self, operand: Operand) -> Option<Value> {
        self.constants
            .get(usize::from(operand.constant_index()?))
            .copied()
    }

    fn truth(&self, stage: &mut Concrete<Arenas>, word: u64) -> Option<bool> {
        if let Some(truth) = self.truth_override {
            return Some(truth);
        }
        let value = Value::from_bits(word);
        // This runner has no heap. Non-immediate values must have their truth
        // supplied by the host adapter, which owns the original argument text.
        if value.as_int().is_none()
            && value.as_number().is_none()
            && !value.is_null()
            && !value.is_undefined()
            && value.as_bool().is_none()
        {
            return None;
        }
        let (unknown, truth) = crate::staged::value::tagged_truthiness(stage, word);
        let decided = stage.not(unknown);
        stage.guard(decided, ())?;
        Some(truth)
    }

    fn miss(&self) {}

    fn edge(&self, condition: Option<bool>) -> Self::Control {
        condition.map_or(Control::Jump, Control::Branch)
    }
}

/// The statically supported register-only subset. Calls and host reads are
/// handled by the closed-entry driver, never by this helper.
pub(crate) fn admit(row: Operation<u64, ()>) -> bool {
    match row {
        Operation::Nop
        | Operation::Jump
        | Operation::JumpIf { .. }
        | Operation::Move { .. }
        | Operation::Return { .. } => true,
        Operation::LoadConst { constant, .. } => constant.immediate().is_some(),
        Operation::CompareJump {
            comparison:
                Comparison::Relation {
                    domain: Domain::Float64,
                    ..
                },
            ..
        } => true,
        Operation::Number(NumberOperation::Arithmetic(operation)) => {
            operation.domain == Domain::Float64 && operation.mode == ArithmeticMode::Canonical
        }
        Operation::Number(NumberOperation::IncDec(_)) => true,
        _ => false,
    }
}

/// Run one admitted row with the interpreter's staged semantics and no VM or heap.
/// `words` contains tagged `Value` bits for this function's registers only.
/// `truth_override` is the raw truthiness of a host-owned string argument, when
/// the row tests one; all other values use the shared tagged truth operation.
pub(crate) fn execute(
    row: Operation<u64, ()>,
    words: &mut Vec<u64>,
    constants: &[Value],
    truth_override: Option<bool>,
) -> Control {
    debug_assert!(admit(row));
    if let Operation::Return { source } = row {
        return Control::Return(words[source.index()]);
    }

    let mut stage = Concrete::over(Arenas::default());
    let mut frame = Registers {
        registers: std::mem::take(words),
        inputs: ScalarInputs {
            constants,
            truth_override,
        },
    };
    let outcome = crate::staged::step(&mut stage, &mut frame, row);
    *words = frame.registers;
    match outcome {
        Step::Value(_) => Control::Next,
        Step::Control(control) => control,
        Step::Unresolved => unreachable!("admitted scalar row left its shared step"),
    }
}

/// Prove a loop descriptor during planning, before execution begins.
pub(crate) fn relational_plan(
    code: &[WideInstruction],
    counter_step: usize,
) -> Option<RelationalPlan> {
    let test = *code.get(counter_step.checked_sub(2)?)?;
    let update = *code.get(counter_step.checked_sub(1)?)?;
    let step = *code.get(counter_step)?;
    let recurrence = RelationalAdd::script(test, update, step)?;
    let Operation::Number(NumberOperation::IncDec(step)) =
        Operation::<u64, ()>::decode_value(step)?
    else {
        return None;
    };
    let Operation::Number(NumberOperation::Arithmetic(update)) =
        Operation::<u64, ()>::decode_generic(update)?
    else {
        return None;
    };
    Some(RelationalPlan {
        recurrence,
        written: [step.destination, update.destination],
    })
}

/// Reuse the interpreter's UnitPrefix reducer on the runner's register-only
/// frame. An unavailable runtime prefix leaves the closed runner to take its
/// ordinary shared rows; it never exits to the VM or replays prior effects.
pub(crate) fn repeat_relational(
    plan: RelationalPlan,
    words: &mut Vec<u64>,
    constants: &[Value],
    fuel: u32,
) -> Option<u32> {
    let mut stage = Concrete::over(Arenas::default());
    let mut frame = Registers {
        registers: std::mem::take(words),
        inputs: ScalarInputs {
            constants,
            truth_override: None,
        },
    };
    let result = plan.recurrence.repeat(
        &mut stage,
        &mut frame,
        |operand| {
            constants
                .get(usize::from(operand.constant_index()?))?
                .as_int()
        },
        fuel,
    );
    *words = frame.registers;
    result
}
