//! `Binary`, `Unary` and comparison-jump steps of an activation with no frame of its own (a native callee, a lane
//! callee): made over the values the records name in the registers and the program's constants, as `Vm::step` makes
//! them in a frame, so the activations stay the lane's unless guest code the step ran made them frames.
use super::body_calls::left_at;
use super::vm_steps::raised_step_status;
use super::*;
use crate::compiled::{LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_MISSED};
use quench_runtime::bytecode::ValueStep;
mod elements;
mod fields;
use elements::{activation_element_step, hole_array_in_lane};
use fields::{activation_field_read, activation_field_write};

/// A value step's operands: left and right (a unary step's is its operand twice).
const OPERANDS: usize = 2;

/// What the value step made: the value it writes to its result register, and whether it takes its jump.
struct Made {
    value: Option<Value>,
    jumps: bool,
}

/// The operand values of the value step `instruction`, read from the registers `r` and the program's constants; `None`
/// for an operand of another kind (a local, which only a frame holds).
fn operand_values(
    cx: *mut LaneContext,
    r: Registers,
    step: ValueStep,
    instruction: WideInstruction,
) -> Option<[Value; OPERANDS]> {
    match step {
        ValueStep::Unary => Some([r.get(instruction.register_b()); OPERANDS]),
        ValueStep::Binary | ValueStep::CompareJump => Some([
            operand_value_in_lane(cx, r, instruction.operand_b().0)?,
            operand_value_in_lane(cx, r, instruction.operand_c().0)?,
        ]),
    }
}

/// An operation the interpreter can complete without allocating, raising or calling
/// guest code. Only commit the result once the operator has answered. Any refusal
/// leaves the registers untouched for the full step.
///
/// # Safety
/// `cx` is the running lane's context and `call_pc` names the step in its active body.
pub(super) unsafe fn decided_step(cx: *mut LaneContext, call_pc: u64) -> Option<u64> {
    // A frameless leaf still has its caller on top. The full step materializes it
    // before looking up the instruction in the leaf's own body.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return None;
    }
    let body = running_body_in_lane(cx);
    let instruction = body.widened(*body.code.get(call_pc as usize)?);
    let step = instruction.op().value_step()?;
    if instruction.result_flags() != 0 || matches!(step, ValueStep::Unary) {
        return None;
    }
    // SAFETY: a native callee can own a different window than the lane context.
    let r = unsafe { operand_registers(cx, instruction) }?;
    let [left, right] = operand_values(cx, r, step, instruction)?;
    decided_outcome(unsafe { vm(cx) }, step, instruction, r, left, right)
}

/// The outcome of a decided value step over `left` and `right`: a binary result is written to its
/// register once the operator answered, a comparison's branch is taken where it holds.
fn decided_outcome(
    vm: &mut Vm,
    step: ValueStep,
    instruction: WideInstruction,
    r: Registers,
    left: Value,
    right: Value,
) -> Option<u64> {
    match step {
        ValueStep::Binary => {
            let destination = instruction.defined_register()?;
            let value = vm.number_binary(instruction.binary_operator(), left, right)?;
            r.set(destination, value);
            Some(LANE_CALL_COMPLETED)
        }
        ValueStep::CompareJump => {
            let holds =
                vm.relation_without_guest(instruction.binary_operator_field(), left, right)?;
            Some(if holds {
                LANE_CALL_COMPLETED
            } else {
                LANE_CALL_BRANCHED
            })
        }
        ValueStep::Unary => None,
    }
}

/// The registers a binary operation reads its operands from: the running native callee's frame when one is
/// on top of the lane (`None` where a local operand is among them, which the context's environment would
/// answer), else the context's registers.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn operand_registers(
    cx: *mut LaneContext,
    instruction: WideInstruction,
) -> Option<Registers> {
    let stack = &unsafe { vm(cx) }.lane_stack;
    if stack.top_is_native() || stack.top_native().is_some() {
        let local = |encoded: u16| {
            quench_runtime::bytecode::Operand(encoded).kind()
                == Some(quench_runtime::bytecode::OperandKind::Local)
        };
        if local(instruction.operand_b().0) || local(instruction.operand_c().0) {
            return None;
        }
        Some(Registers(stack.top_frame()?.window_ptr()))
    } else {
        Some(unsafe { (*cx).registers })
    }
}

/// The step `instruction` of its operand values `[left, right]`.
fn make(
    vm: &mut Vm,
    code: &ResidualProgram,
    (step, instruction): (ValueStep, WideInstruction),
    [left, right]: [Value; 2],
) -> Result<Made, JsError> {
    Ok(match step {
        ValueStep::Binary => Made {
            value: Some(vm.binary(code, instruction.binary_operator(), left, right)?),
            jumps: false,
        },
        ValueStep::Unary => Made {
            value: Some(vm.unary(code, instruction.unary_operator(), left)?),
            jumps: false,
        },
        ValueStep::CompareJump => Made {
            value: None,
            jumps: !vm.binary_truthy(code, instruction.binary_operator_field(), left, right)?,
        },
    })
}

/// The record at `call_pc` of the innermost activation, where it is a value step (a `Binary`, a `Unary` or a comparison
/// jump that defines no local): `LANE_CALL_COMPLETED` with the result written, `LANE_CALL_BRANCHED` where the jump is
/// taken, `LANE_CALL_LEFT` where guest code the step ran made the activations frames, which resume after it,
/// `LANE_CALL_MISSED` where an operand is no register or constant, `raised_step_status` where the step raised (the
/// error stashed for the general path); `None` for any other record. A returning record is made as the step that writes its result register: the
/// body's own `Return` row completes the activation with it.
///
/// # Safety
/// As `body_general_step`; `record` is the record at `call_pc`.
pub(super) unsafe fn activation_value_step(
    cx: *mut LaneContext,
    call_pc: u64,
    record: WideInstruction,
) -> Option<u64> {
    let instruction = record.without_return();
    // The opcode catalog already identifies arithmetic and comparison steps.
    // They cannot be field, element or literal operations. A flagged step still
    // needs the general path to complete its result.
    if let Some(step) = instruction.op().value_step() {
        return (instruction.result_flags() == 0)
            .then(|| unsafe { value_step_in_lane(cx, call_pc, instruction, step) });
    }
    if let Some(status) = unsafe { activation_field_read(cx, call_pc, instruction) } {
        return Some(status);
    }
    if let Some(status) = unsafe { activation_field_write(cx, call_pc, instruction) } {
        return Some(status);
    }
    if let Some(status) = unsafe { activation_element_step(cx, call_pc, instruction) } {
        return Some(status);
    }
    let effect = crate::compiled::lane_words::ArrayEffect::decode(instruction)?;
    Some(unsafe { activation_literal_step(cx, effect) })
}

/// The value step `instruction` of `step` at `call_pc` of the innermost activation makes over the registers and the
/// program's constants, as `activation_value_step` answers it.
///
/// # Safety
/// As `activation_value_step`.
unsafe fn value_step_in_lane(
    cx: *mut LaneContext,
    call_pc: u64,
    instruction: WideInstruction,
    step: ValueStep,
) -> u64 {
    let r = unsafe { (*cx).registers };
    let Some(values) = operand_values(cx, r, step, instruction) else {
        return LANE_CALL_MISSED;
    };
    let ip = unsafe { (*cx).base.add(call_pc as usize) };
    let Some(made) = in_place_in_lane(cx, ip, |vm, code| {
        make(vm, code, (step, instruction), values)
    }) else {
        return raised_step_status(cx, r, ip);
    };
    // Guest code the step ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    if let Some(value) = made.value {
        after.set(instruction.result_register(), value);
    }
    if after.0 == r.0 {
        return if made.jumps {
            LANE_CALL_BRANCHED
        } else {
            LANE_CALL_COMPLETED
        };
    }
    let resume = if made.jumps {
        unsafe { (*cx).base.add(instruction.jump_target() as usize) }
    } else {
        following(ip)
    };
    left_at(cx, resume, made.value.unwrap_or(Value::UNDEFINED))
}

/// `LANE_CALL_COMPLETED` where the step an activation ran left its registers in place, else `LANE_CALL_LEFT` with the
/// activations left at the record after `ip` holding `written`, as guest code the step ran made them frames.
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers, as the step read them.
unsafe fn settle_step(cx: *mut LaneContext, ip: Ip, r: Registers, written: Value) -> u64 {
    if unsafe { (*cx).registers }.0 == r.0 {
        return LANE_CALL_COMPLETED;
    }
    left_at(cx, following(ip), written)
}

/// Apply a decoded literal effect to the innermost activation's registers.
///
/// # Safety
/// The activation owns the registers named by the effect.
pub(super) unsafe fn activation_literal_step(
    cx: *mut LaneContext,
    effect: crate::compiled::lane_words::ArrayEffect,
) -> u64 {
    use crate::compiled::lane_words::ArrayEffect;
    let r = unsafe { (*cx).registers };
    match effect {
        ArrayEffect::Make(result, allocation) => unsafe {
            hole_array_in_lane(cx, r, result, allocation)
        },
        ArrayEffect::Define {
            array,
            value,
            index,
        } => {
            if unsafe { vm(cx) }.define_literal_element(r.get(array), index as usize, r.get(value))
            {
                LANE_CALL_COMPLETED
            } else {
                LANE_CALL_MISSED
            }
        }
    }
}


