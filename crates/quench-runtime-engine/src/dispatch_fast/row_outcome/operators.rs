//! The resolution of `operator_row_full`: the Number step of an operator record over its operands, and
//! the form it transfers to where the step refuses (`widened_row`) or where a pair is no Number pair
//! (`general_step`). `operator_row_full` (`lane_frame/operator_rows.rs`) performs the outcome.

use super::*;
use crate::dispatch_fast::proof::{self, Why};
use crate::dispatch_fast::general_step;
use crate::dispatch_fast::lane_frame::{
    FLAG_UNREAD, OPERANDS_ANY, OPERANDS_NOTED, OPERANDS_PROVEN, OPERANDS_REGISTER_CONSTANT,
    OPERANDS_REGISTERS, OPERANDS_CONSTANT_REGISTER, OperatorFrame, binary_number_shape, OperandForm,
    operator_frame, operator_row, step_binary_number,
};
use quench_runtime::bytecode::{Operand, OperandKind};
use quench_facts::fact_edge::{EdgeEvent, FactEdge};
use quench_runtime::staged::{NumberOperation, Step};

/// The operand kinds `form` states, asserted to the optimizer: `specialize_plain_operators` chose the
/// form from the record's own operand kinds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn assert_form_operands<const FORM: u8>(i: &LaneInstruction) {
    // SAFETY: `specialize_plain_operators` chose `FORM` from the record's own operand kinds.
    unsafe {
        if const { OperandForm::<FORM>::FACTS.left_register } {
            std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Register));
        }
        if const { OperandForm::<FORM>::FACTS.left_constant } {
            std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Constant));
        }
        if const { OperandForm::<FORM>::FACTS.right_register } {
            std::hint::assert_unchecked(Operand(i.c).kind() == Some(OperandKind::Register));
        }
        if const { OperandForm::<FORM>::FACTS.right_constant } {
            std::hint::assert_unchecked(Operand(i.c).kind() == Some(OperandKind::Constant));
        }
    }
}

/// The guarded form: each register's int32 tag is tested here, once per execution. An int32 pair
/// continues in the proven instance over the same record; any other pair requickens the record to its
/// general form for good.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn guarded_outcome<const OP: u16, const ACC: u8, const OPERATOR: u8>(r: Registers, i: &LaneInstruction) -> RowOutcome {
    // SAFETY: both operands are registers (`assert_form_operands`).
    let (left, right) = unsafe {
        (Operand(i.b).register_index().unwrap_unchecked(), Operand(i.c).register_index().unwrap_unchecked())
    };
    let edge = FactEdge::at(EdgeEvent::Miss);
    if r.int(left, &edge).is_some() && r.int(right, &edge).is_some() {
        return RowOutcome::Sibling(lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_PROVEN>; OP, ACC, OPERATOR, OPERANDS_PROVEN));
    }
    let general = lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS);
    RowOutcome::Requicken(general, Why::WIDEN, Then::Sibling(general))
}

/// The twin a noting form requickens to after its note: the same step, which notes nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn noted_twin<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>() -> LaneRow {
    const NOTED_REGISTERS: u8 = OPERANDS_REGISTERS | OPERANDS_NOTED;
    const NOTED_REGISTER_CONSTANT: u8 = OPERANDS_REGISTER_CONSTANT | OPERANDS_NOTED;
    const NOTED_CONSTANT_REGISTER: u8 = OPERANDS_CONSTANT_REGISTER | OPERANDS_NOTED;
    const NOTED_ANY: u8 = OPERANDS_ANY | OPERANDS_NOTED;
    if const { OperandForm::<FORM>::FACTS.twin == NOTED_REGISTERS } {
        lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_REGISTERS>; OP, ACC, OPERATOR, NOTED_REGISTERS)
    } else if const { OperandForm::<FORM>::FACTS.twin == NOTED_REGISTER_CONSTANT } {
        lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_REGISTER_CONSTANT>; OP, ACC, OPERATOR, NOTED_REGISTER_CONSTANT)
    } else if const { OperandForm::<FORM>::FACTS.twin == NOTED_CONSTANT_REGISTER } {
        lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_CONSTANT_REGISTER>; OP, ACC, OPERATOR, NOTED_CONSTANT_REGISTER)
    } else {
        lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_ANY>; OP, ACC, OPERATOR, NOTED_ANY)
    }
}

/// The form a Number form's step widens to where its result left int32 or the step refused: `None`
/// where the pair is no Number pair, which takes the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn widened_row<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>() -> Option<LaneRow> {
    if const { OperandForm::<FORM>::FACTS.widened == OPERANDS_REGISTERS } {
        Some(lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS))
    } else if const { OperandForm::<FORM>::FACTS.widened == OPERANDS_REGISTER_CONSTANT } {
        Some(lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT>; OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT))
    } else if const { OperandForm::<FORM>::FACTS.widened == OPERANDS_ANY } {
        // An int32 constant's or a Number form's pair is no Number pair (a concatenation, a BigInt, a
        // mixed relation): the any form, whose step asks the lane's pure binary (`binary_values`).
        Some(lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_ANY>; OP, ACC, OPERATOR, OPERANDS_ANY))
    } else {
        None
    }
}

/// The note of a value a noting form's step made: its operand pair's feedback, and the twin the site
/// requickens to once the kinds settled. The record is still the one the step read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn note_value<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>(
    cx: *mut LaneContext,
    ip: Ip,
    operands: (Value, Value),
    value: u64,
) {
    if !unsafe { crate::dispatch_fast::operand_feedback::collects_feedback(cx) } {
        requicken(cx, ip, noted_twin::<OP, ACC, OPERATOR, FORM>(), Why::INSTALL);
        return;
    }
    // A relation's result is a Boolean, which only its operands' tags decide.
    let relation = const {
        matches!(binary_number_shape(OPERATOR as u32), Some(NumberOperation::RelationValue(_)))
    };
    let result = if relation { operands.0 } else { Value::from_bits(value) };
    // SAFETY: the record is this arithmetic record of the running view.
    // An int32 pair notes nothing, so only a noted pair asks whether the kinds settled.
    if unsafe { proof::derivation::operands_settled(cx, ip, operands, result, const { OperandForm::<FORM>::FACTS.general }) } {
        requicken(cx, ip, noted_twin::<OP, ACC, OPERATOR, FORM>(), Why::INSTALL);
    }
}

/// The step's refusal: the widened form over the same operands, else the general step of this execution.
#[cold]
#[inline(never)]
fn widened_outcome<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    view: Carried,
) -> RowOutcome {
    match widened_row::<OP, ACC, OPERATOR, FORM>() {
        Some(widened) => RowOutcome::Requicken(widened, Why::WIDEN, Then::Sibling(widened)),
        None => RowOutcome::Resume(general_step(cx, r, ip, view)),
    }
}

/// The frame of the Number step: the operator frame, with the form's general, int32 constant and proof facts.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_frame<const OP: u16, const ACC: u8, const FORM: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> OperatorFrame<ACC> {
    let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
    // A Number form's refused operands (an int32 overflow, `a * k` past int32) widen to the next form
    // below, not to the VM's binary call-out. The `ANY` form keeps it, as it has no widening of its own.
    if const { !OperandForm::<FORM>::FACTS.general } {
        frame.general = false;
    }
    // The int32 constant the view folded into the record's `mode` (`specialize_plain_operators`).
    if const { OperandForm::<FORM>::FACTS.int32_constant } {
        frame.reads = frame.reads.with_immediate(Value::integer(i.mode as u32 as i32));
    }
    // The view's int32 kinds proved each register operand an int32 (`int_kinds`).
    if const { OperandForm::<FORM>::FACTS.proven() } {
        frame.operands_int = true;
    }
    frame
}

/// The Number operation of `OPERATOR` over the record's operands, of the form's operation kind.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_operation<const OPERATOR: u8, const FORM: u8>(i: &LaneInstruction) -> Option<NumberOperation> {
    let (left, right) = (Operand(i.b), Operand(i.c));
    if const { OperandForm::<FORM>::FACTS.int32_operation } {
        quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, Register::from_raw(i.a), left, right)
    } else {
        quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, Register::from_raw(i.a), left, right)
    }
}

/// The fallback of a record no Number form reads: the generic record, which requickens to itself.
#[cold]
#[inline(never)]
fn generic_outcome<const OP: u16, const ACC: u8>() -> RowOutcome {
    let generic = lane_row!(generated_row; OP, ACC, FLAG_UNREAD, false);
    RowOutcome::Requicken(generic, Why::WIDEN, Then::Sibling(generic))
}

type OperatorResolveFn =
    fn(*mut LaneContext, Registers, Ip, &LaneInstruction, Carried) -> RowOutcome;

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn resolve_operator_guarded<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>(
    _cx: *mut LaneContext,
    r: Registers,
    _ip: Ip,
    i: &LaneInstruction,
    _view: Carried,
) -> RowOutcome {
    assert_form_operands::<FORM>(i);
    guarded_outcome::<OP, ACC, OPERATOR>(r, i)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn resolve_operator_number<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    assert_form_operands::<FORM>(i);
    let Some(number) = number_operation::<OPERATOR, FORM>(i) else {
        return generic_outcome::<OP, ACC>();
    };
    let mut stage = read_stage(cx);
    let mut frame = number_frame::<OP, ACC, FORM>(cx, r, ip, i, view);
    let operands = noted_operands::<FORM>(cx, r, i);
    match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
        Step::Value(value) => {
            if const { OperandForm::<FORM>::FACTS.notes } {
                note_value::<OP, ACC, OPERATOR, FORM>(cx, ip, operands, value);
            }
            let acc = Slot::of(Value::from_bits(value));
            RowOutcome::Continue(r, following(ip), Carried { acc, ..view })
        }
        _ => widened_outcome::<OP, ACC, OPERATOR, FORM>(cx, r, ip, view),
    }
}

const fn select_operator_resolve<
    const OP: u16,
    const ACC: u8,
    const OPERATOR: u8,
    const FORM: u8,
>() -> OperatorResolveFn {
    if OperandForm::<FORM>::FACTS.guarded() {
        resolve_operator_guarded::<OP, ACC, OPERATOR, FORM>
    } else {
        resolve_operator_number::<OP, ACC, OPERATOR, FORM>
    }
}

/// `operator_row_full`'s resolution: the Number step over the record's operands, which continues the record
/// with its value; a value the form notes is noted, and the site requickens to its twin once settled. A step
/// that refuses widens the record, and a pair no Number form takes runs the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn resolve_operator_row_full<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    (const { select_operator_resolve::<OP, ACC, OPERATOR, FORM>() })(cx, r, ip, i, view)
}

/// The operand pair a noting form reads before its step writes its register: the record's operands where
/// the form notes, else nothing.
fn noted_operands<const FORM: u8>(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> (Value, Value) {
    if const { OperandForm::<FORM>::FACTS.notes }
        && unsafe { crate::dispatch_fast::operand_feedback::collects_feedback(cx) }
    {
        crate::dispatch_fast::operand_feedback::row_operands(cx, r, i)
    } else {
        (Value::integer(0), Value::integer(0))
    }
}
