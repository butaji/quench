//! dispatch_fast: binary operands.
#![allow(unused_imports)]
use super::*;

#[cfg(test)]
/// A read's value may occupy either side of canonical commutative Number arithmetic.
/// Its register was already written, so reading the other register preserves aliases.
/// Ordered operations retain both original operands. A non-Number still declines through
/// the shared Number operation; its original record owns evaluation/coercion order.
#[inline(always)]
pub(super) fn read_number_operands<const OP: u32>(
    r: Registers,
    operator: &LaneInstruction,
    other: u16,
    element: Value,
) -> (Value, Value) {
    if quench_runtime::vm::operations::number_result_is_commutative(OP) {
        (element, r.get(other))
    } else {
        (r.get(operator.b), r.get(operator.c))
    }
}

/// The value of `left operator right` where it runs no guest code (the pure part of a returning
/// `Binary`, which the lane frame answers a row's `Binary` or `Equality` call-out with).
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn binary_values(
    cx: *mut LaneContext,
    operator: u32,
    left: Value,
    right: Value,
) -> Option<Value> {
    unsafe { binary_values_classified(cx, operator, left, right, Value::numeric_pair(left, right)) }
}

/// `binary_values` of operands whose classification `pair` is `Value::numeric_pair(left,
/// right)`, which a caller that has classified them already passes so the Number path
/// does not classify them again. The same value as `binary_values` for the same operands.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn binary_values_classified(
    cx: *mut LaneContext,
    operator: u32,
    left: Value,
    right: Value,
    pair: quench_runtime::value::NumericPair,
) -> Option<Value> {
    match unsafe { vm(cx) }.number_binary_classified(operator, left, right, pair) {
        Some(value) => Some(value),
        None => unsafe { binary_values_declined(cx, operator, left, right) },
    }
}

/// `binary_values_classified` of operands the Number path declines: the operator's plan
/// (`Vm::binary_without_guest`), whose value may be allocated. Out of line and cold: the lane's
/// Number operations never reach it.
///
/// # Safety
/// `cx` is the running lane's context.
#[cold]
#[inline(never)]
unsafe fn binary_values_declined(
    cx: *mut LaneContext,
    operator: u32,
    left: Value,
    right: Value,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let value = vm.binary_without_guest(unsafe { &*(*cx).code }, operator, left, right)?;
    note_allocation(vm);
    Some(value)
}

/// `+` of a string left operand and a string or Number right one, by the VM's concatenation
/// (`Vm::primitive_concatenation`), whose value may be allocated: the step of a concatenation
/// site, for which the Number path and its operand notes decide nothing. `None` for any other
/// pair, which the row's general form decides.
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers.
#[inline(always)]
pub(super) unsafe fn concatenation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    let left = operand_value_in_lane(cx, r, i.b)?;
    let vm = unsafe { vm(cx) };
    if !vm.is_string(left) {
        return None;
    }
    let right = operand_value_in_lane(cx, r, i.c)?;
    // SAFETY: the context's program outlives the lane run.
    let value = vm.primitive_concatenation(unsafe { &*(*cx).code }, left, right)?;
    note_allocation(vm);
    Some(value)
}

/// The value of a returning `Binary`, which keeps its operands encoded: each operand is read
/// once (`operand_value_in_lane`, so a register, a folded constant or a plain local), after two
/// integer registers are tried as they stand. Two int32 operands decide it in place (`integer_binary`), as the operator-specialized records decide
/// theirs; the other operands are classified once (`Value::numeric_pair`) for the general value.
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers.
#[inline(always)]
pub(super) unsafe fn returning_binary_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    // Two integer registers decide it without decoding the operands further.
    let register = |encoded: u16| {
        let operand = quench_runtime::bytecode::Operand(encoded);
        (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Register))
            .then(|| r.get(operand.payload()))
    };
    if let (Some(left), Some(right)) = (register(i.b), register(i.c))
        && let Some((a, b)) = Value::int_pair(left, right)
        && let Some(value) = quench_runtime::vm::operations::integer_binary(i.imm(), a, b)
    {
        return Some(value);
    }
    let left = operand_value_in_lane(cx, r, i.b)?;
    let right = operand_value_in_lane(cx, r, i.c)?;
    // A folded constant takes the integer path a register's value does; any other pair is
    // classified once, and the Number path reuses that classification.
    if let Some((a, b)) = Value::int_pair(left, right)
        && let Some(value) = quench_runtime::vm::operations::integer_binary(i.imm(), a, b)
    {
        return Some(value);
    }
    unsafe { binary_values_classified(cx, i.imm(), left, right, Value::numeric_pair(left, right)) }
}

/// `+` of operands that become strings without guest code (`Vm::primitive_concatenation`),
/// which allocates the result; `None` leaves any other `+` to the general path. Out of line,
/// so the numeric handlers that fall back to it keep their code.
#[inline(never)]
pub(super) fn concat_value(cx: *mut LaneContext, left: Value, right: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let value = vm.primitive_concatenation(unsafe { &*(*cx).code }, left, right)?;
    note_allocation(vm);
    Some(value)
}

/// `lane_return_value!` past the common return (`complete_plain_activation_in_lane`): any
/// other activation's completion, or the frame's return. Out of line, so the returning
/// handlers keep their registers.
#[inline(never)]
pub(super) fn return_value_general_in_lane(cx: *mut LaneContext, ip: Ip, value: Value) -> Resumed {
    // Another program's activation, which a program that calls across programs returns from
    // as often as the common return, completes without the frame the other completions need.
    if let Some(resumed) = complete_native_step_in_lane(cx, value) {
        return resumed;
    }
    if let Some(resumed) = lane_complete_wasm_activation(cx, value) {
        return resumed;
    }
    if let Some(resumed) = quench_runtime::staged::call_return::step_cross_return_of(
        &mut completions::LaneChain { cx },
        value,
    ) {
        return resumed;
    }
    if let Some(resumed) = quench_runtime::staged::call_return::step_returning_chain_of(
        &mut completions::LaneChain { cx },
        value,
    ) {
        return resumed;
    }
    return_value_other_in_lane(cx, ip, value)
}

/// The return of a native's callback activation, one per element or comparison: an array
/// callback's (`Completion::ArrayStep`) takes the step of its iteration, any other native's
/// (`Completion::ReturnsToNative`, a sort's comparator, a prepared callback) ends the run with
/// the value. Tested first among the returns past the common one, since neither is a Wasm,
/// cross-program or chained activation, so a callback loop pays none of their tests. `None`
/// for any other activation.
#[inline(always)]
pub(super) fn complete_native_step_in_lane(cx: *mut LaneContext, value: Value) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    // Read where it is (a header's side record, a step header or a record), no spill.
    match vm.lane_stack.top_frame().and_then(|frame| frame.script()) {
        Some(script) if script.completion == Completion::ArrayStep => {
            step_array_iteration_in_place_in_lane(cx, value)
        }
        Some(script) if script.completion == Completion::ReturnsToNative => {
            complete_native_callback_in_lane(cx, value)
        }
        _ => None,
    }
}

/// `return_value_general_in_lane` of any other activation's completion, or the frame's return.
#[inline(never)]
pub(super) fn return_value_other_in_lane(cx: *mut LaneContext, ip: Ip, value: Value) -> Resumed {
    if let Some(resumed) = complete_returning_in_lane(cx, ip, value) {
        return resumed;
    }
    if unsafe { (*cx).returns_script_frame } {
        // This completion already owns its value; native SSA may never have
        // written the Return register. Publish it if this frame cannot retire.
        return Resumed::Exit(return_script_frame_in_lane(cx, ip, value, true));
    }
    Resumed::Exit(frame_return(unsafe { vm(cx) }, ip, value))
}

/// The function `LoadCallee` reads (`ActivationView::callee`): the innermost script activation's, or the
/// frame's when none runs, as its activation filled its self binding (`Vm::initialize_frame_locals`).
/// `None` where the innermost activation is not a script or is windowed, which the general step reads.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn running_callee(cx: *mut ()) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    match vm.lane_stack.top_frame().map(|frame| frame.kind()) {
        // A windowed activation names the owner of its frame, which is the record's.
        Some(ActivationKind::Script(script)) if !script.completion.is_windowed() => {
            Some(script.callee)
        }
        Some(_) => None,
        None => Some(
            vm.frames[unsafe { (*cx).frame() }]
                .context
                .callee()
                .unwrap_or(Value::UNDEFINED),
        ),
    }
}
