//! `Unary` records answered in the lane where the conversion runs no guest code.
use super::*;

/// A `Unary` record's value where it runs no guest code and throws nothing: logical not and
/// `typeof` of any value, and every other operator of a Number, String, Boolean, null or
/// undefined, whose conversions are pure.
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn unary_value(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    unsafe { unary_values(cx, i.imm(), r.get(Register::from_raw(i.b))) }
}

/// `unary_value` of `operator` over `operand` (the lane frame's answer to a row's unary
/// operator, `NumericFrame::general_unary`): `Vm::unary` where it runs no guest code
/// (`Vm::unary_runs_no_guest`), a raise left to the general path.
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn unary_values(
    cx: *mut LaneContext,
    operator: u32,
    operand: Value,
) -> Option<Value> {
    // A Number operand of a Number operator (negation, plus, increments): its result made
    // here, where `Vm::unary` would be a call (Box2D's `-x` on doubles).
    if operator == quench_runtime::bytecode::UNARY_OP_EXACT_NEG {
        if let Some(int) = operand.as_int() {
            if let Some(neg) = int.checked_neg() {
                return Some(Value::integer(neg));
            }
        } else if let Some(float) = operand.as_number() {
            return Some(Value::from_float_bits64((-float).to_bits()));
        }
    } else if operator == quench_runtime::bytecode::UNARY_OP_INT64_NOT
        && let Some(int) = operand.as_int()
    {
        return Some(Value::integer(!int));
    } else if let Some(number) = operand.as_number()
        && let Some(result) = quench_runtime::vm::operations::number_unary_result(operator, number)
    {
        return Some(Value::number(result));
    }
    unsafe { unary_in_vm(cx, operator, operand) }
}

/// `Vm::unary` of an operator and operand it runs no guest code for; a conversion or `typeof`'s name
/// can allocate.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(never)]
unsafe fn unary_in_vm(cx: *mut LaneContext, operator: u32, operand: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if !vm.unary_runs_no_guest(operator, operand) {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let value = vm.unary(unsafe { &*(*cx).code }, operator, operand).ok()?;
    note_allocation(vm);
    Some(value)
}
