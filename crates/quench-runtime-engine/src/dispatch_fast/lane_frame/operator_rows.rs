//! Operator rows: the arithmetic and returning operator instances, and the Number step of a fixed operator.

use super::*;
use quench_runtime::bytecode::OperandKind;
use quench_runtime::staged::numeric::RelationValueOperation;
use super::super::row_outcome::resolve_operator_row_full;

#[path = "operator_forms.rs"]
mod operator_forms;
pub(crate) use operator_forms::*;

/// The int32 flag a returning constant-right `Binary` of `operator` is keyed by (`returning_operator_row`). An
/// int32 constant changes its code only where the operation is integral (`numeric::by_facts`), which float
/// division is not, so its rows with and without one are one instance.
pub(crate) const fn operator_int32_key(operator: u8, int32: bool) -> bool {
    int32 && operator as u32 != quench_runtime::vm::operations::BINARY_OP_FLOAT_DIV
}

/// The miss of a returning constant-right `Binary` of `operator` at leaf form `leaf` (`operator_return_code`).
const fn operator_miss(operator: u8, leaf: u8) -> LaneRow {
    protocol_miss(operator_return_code(operator, leaf))
}

script_handler! {
    /// The lane handler of a returning `Binary` of arithmetic operator `OPERATOR` (a `BinaryOperator`'s
    /// value) on a register and a constant, at leaf form `LEAF` (`operator_leaf_key`), whose RETURN
    /// parameter is `operator_return_code(OPERATOR, LEAF)` (`operator_miss`). The operator is static, so the
    /// row builds the staged `Binary` operation directly (`numeric::int32_binary_operation` where the record's constant is an
    /// int32 `INT32`, else `numeric::binary_operation`): the left operand is the record's register, the
    /// right one its constant, which the record's immediate (the operator field) no longer holds, so the
    /// frame's reads answer it from the record's own constant word. It runs over the frame `returning_row`
    /// runs over, and completes the activation with its value. Any other step, and a record whose flags
    /// are not exactly the return, takes the record's protocol miss (`protocol_miss`), which completes the
    /// value itself.
    pub(crate) fn returning_operator_row<OP: u16, OPERATOR: u8, LEAF: u8, INT32: bool>(cx, r, ip, i, view) {
        if i.a & !quench_runtime::bytecode::REGISTER_MASK != quench_runtime::bytecode::RETURN_REGISTER {
            sibling!(const { operator_miss(OPERATOR, LEAF) }.dispatch(), r, ip, view)
        }
        let destination = quench_runtime::bytecode::Register::from_raw(i.a & quench_runtime::bytecode::REGISTER_MASK);
        // The register's payload and the one constant the record holds (`Reads::of_jump`'s immediate),
        // stated as such, so the step decodes neither operand's kind.
        let left = Operand::register(i.b & Operand::PAYLOAD_MASK);
        let right = Operand::constant(0).expect("constant index 0 fits an operand");
        let number = if INT32 {
            // A relation to an int32 constant compares int32s: any other left operand leaves at the miss.
            match quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, destination, left, right) {
                Some(NumberOperation::RelationValue(relation)) => Some(NumberOperation::RelationValue(RelationValueOperation {
                    domain: quench_runtime::staged::Domain::Int32, ..relation })),
                other => other,
            }
        } else {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, destination, left, right)
        };
        let Some(number) = number else {
            sibling!(const { operator_miss(OPERATOR, LEAF) }.dispatch(), r, ip, view)
        };
        let mut stage = read_stage(cx);
        let mut frame = operator_frame::<OP, ACC_NONE>(cx, r, ip, view, false);
        frame.reads = Reads::of_jump(cx, Some(i.constant()));
        match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => {
                // An int32 row's result is an integer already; a Float64 one is made as its canonical Value
                // (`Value::number`), so an integral result is the integer it is.
                let value = Value::from_bits(value);
                let value = if INT32
                    || OPERATOR as u32 >= quench_runtime::vm::operations::BINARY_OP_EXACT_ADD
                {
                    value
                } else {
                    value.as_number().map_or(value, Value::number)
                };
                resume!(cx, returned_in_lane::<LEAF>(cx, ip, value))
            }
            Step::Control(_) | Step::Unresolved => sibling!(const { operator_miss(OPERATOR, LEAF) }.dispatch(), r, ip, view),
        }
    }
}

/// The activation completed with the value its returning record made (`returning_operator_row` and its miss).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn returned_in_lane<const LEAF: u8>(cx: *mut LaneContext, ip: Ip, value: Value) -> Resumed {
    by_leaf!(
        LEAF,
        |L| super::super::complete_plain_activation_in_lane::<L>(cx, value)
    )
    .unwrap_or_else(|| super::super::return_value_general_in_lane(cx, ip, value))
}

/// The miss of a returning constant-right `Binary`: its completion, or the exit where the pure operator leaves.
fn returning_operator_miss_step<const OPERATOR: u32, const LEAF: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let destination = quench_runtime::bytecode::Register::from_raw(i.a & quench_runtime::bytecode::REGISTER_MASK);
    let left = Operand::register(i.b & Operand::PAYLOAD_MASK);
    let right = Operand::constant(0).expect("constant index 0 fits an operand");
    let Some(number) = quench_runtime::staged::numeric::binary_operation(OPERATOR, destination, left, right) else {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    };
    let mut stage = read_stage(cx);
    let mut frame = operator_frame::<{ quench_runtime::bytecode::index::BINARY as u16 }, ACC_NONE>(cx, r, ip, view, false);
    frame.reads = Reads::of_jump(cx, Some(i.constant()));
    match quench_runtime::staged::numeric::step_of::<quench_runtime::staged::numeric::kind::Any_, _, _>(&mut stage, &mut frame, number) {
        Step::Value(value) => {
            let value = Value::from_bits(value);
            let value = if OPERATOR >= quench_runtime::vm::operations::BINARY_OP_EXACT_ADD {
                value
            } else {
                value.as_number().map_or(value, Value::number)
            };
            returned_in_lane::<LEAF>(cx, ip, value)
        }
        Step::Control(_) | Step::Unresolved => Resumed::Exit(exit(cx, LaneExit::At((ip) as usize))),
    }
}

miss_projection! {
    /// The miss of a returning constant-right `Binary` of arithmetic operator `OPERATOR`
    /// (`returning_operator_row`), whose Number row declined its operands: the same staged row in
    /// Float64 with the VM's pure binary operator (`binary_values`) answering what the words leave,
    /// so an int32 overflow widens, other Numbers, a concatenation and BigInts complete the activation
    /// in the lane. A pair the pure operator leaves (a conversion that runs guest code) exits.
    #[inline(never)]
    pub(crate) fn returning_operator_miss<OPERATOR: u32, LEAF: u8>(cx, r, ip, i, view)
        chain [ resume returning_operator_miss_step::<OPERATOR, LEAF>(cx, r, ip, i, view) ]
}

/// The equality's value written as its accumulator, or `None` where `general_step_in_lane` takes the record.
fn equality_step<const OP: u16, const ACC: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let operation = Operation::decode_equality(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i)))?;
    let mut stage = read_stage(cx);
    let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
    match quench_runtime::staged::step_of::<quench_runtime::staged::op_kind::kind_types::Equality_, _, _>(&mut stage, &mut frame, operation) {
        Step::Value(value) => Some(Resumed::At(r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view })),
        Step::Control(_) | Step::Unresolved => None,
    }
}

miss_projection! { @raw
    /// An equality `Binary` (`==`, `!=`, `===`, `!==`, `equality_row_of`): the staged Equality row
    /// (`generic::decide` over the words, else the VM's equality), so a test against `null`, `undefined`,
    /// a Boolean or an object stays in the lane as a Number pair does.
    pub(crate) fn equality_row<OP: u16, ACC: u8>(cx, r, ip, i, view)
        chain [ let Some(resumed) = equality_step::<OP, ACC>(cx, r, ip, i, view), else sibling!(general_step_in_lane); resume resumed ]
}

/// The steady entry's Number operation over the record's operands, or `None` where `operator_row_full` takes the record.
fn steady_number<const ACC: u8, const OPERATOR: u8, const FORM: u8>(r: Registers, i: &LaneInstruction) -> Option<NumberOperation> {
    if const { ACC != ACC_NONE || !(form_facts(FORM).int32_constant || form_facts(FORM).proven || form_facts(FORM).guarded) } {
        return None;
    }
    // Every steady form's left operand is a register (`specialize_plain_operators`), and the register pairs' right
    // one too; the int32 forms' right operand is the int32 constant the record's `mode` holds. The operands are
    // rebuilt with those kinds as constants, so the step's reads fold their kind dispatch: an assumption on the
    // record's own kind bits did not survive every inlining, and the row re-dispatched on them per execution.
    let right_kind = if const { form_facts(FORM).right_constant } {
        OperandKind::Constant
    } else {
        OperandKind::Register
    };
    // SAFETY: as above; stated too, so the payloads' masks fold where LLVM keeps the assumption.
    unsafe { std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Register)) };
    let (left, right) = (Operand(i.b).payload(), Operand(i.c).payload());
    // A guarded pair of int32s runs the proven body here, its operands already decoded.
    let edge = quench_facts::fact_edge::FactEdge::at(quench_facts::fact_edge::EdgeEvent::Miss);
    if const { form_facts(FORM).guarded } && (r.int(Register::from_raw(left), &edge).is_none() || r.int(Register::from_raw(right), &edge).is_none()) {
        return None;
    }
    if const { form_facts(FORM).int32_constant && !form_facts(FORM).proven } && r.int(Register::from_raw(left), &edge).is_none() {
        return None;
    }
    let (left, right) = (Operand::new(OperandKind::Register, left), Operand::new(right_kind, right));
    if const {
        form_facts(FORM).int32_operation
            || (OPERATOR as u32 >= quench_runtime::vm::operations::BINARY_OP_EXACT_ADD
                && OPERATOR as u32 != quench_runtime::vm::operations::BINARY_OP_FLOAT_DIV)
    } {
        quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, i.a, left, right)
    } else {
        quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right)
    }
}

/// The steady entry's Number step over the record's operands, or `None` where `operator_row_full` takes the record.
fn operator_steady_step<const OP: u16, const ACC: u8, const OPERATOR: u8, const FORM: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let number = steady_number::<ACC, OPERATOR, FORM>(r, i)?;
    let mut stage = read_stage(cx);
    let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
    frame.general = false;
    if const { form_facts(FORM).int32_constant } {
        frame.reads = frame.reads.with_immediate(Value::integer(i.mode as u32 as i32));
    }
    frame.operands_int = true;
    match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
        Step::Value(value) => Some(Resumed::At(r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view })),
        Step::Control(_) | Step::Unresolved => None,
    }
}

miss_projection! { @raw
    /// `operator_row_full`'s steady entry, the handler a record installs: an int32 form whose
    /// register needs no accumulator decides its int32 operands once and runs the Number step with
    /// them proved, so the step holds no conversion or call-out and the handler no stack frame.
    /// Every other form, operand pair or step outcome runs the full row over the same record, which
    /// the step has not written.
    pub(crate) fn operator_row<OP: u16, ACC: u8, OPERATOR: u8, FORM: u8>(cx, r, ip, i, view) {
        let full: Handler = operator_row_full::<OP, ACC, OPERATOR, FORM>;
        if const { ACC != ACC_NONE || !(form_facts(FORM).int32_constant || form_facts(FORM).proven() || form_facts(FORM).guarded()) } {
            sibling!(full, r, ip, view)
        }
        // Every steady form's left operand is a register (`specialize_plain_operators`), and the register pairs' right
        // one too; the int32 forms' right operand is the int32 constant the record's `mode` holds. The operands are
        // rebuilt with those kinds as constants, so the step's reads fold their kind dispatch: an assumption on the
        // record's own kind bits did not survive every inlining, and the row re-dispatched on them per execution.
        let right_kind = if const { form_facts(FORM).right_constant } {
            OperandKind::Constant
        } else {
            OperandKind::Register
        };
        // SAFETY: as above; stated too, so the payloads' masks fold where LLVM keeps the assumption.
        unsafe { std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Register)) };
        let (left, right) = (Operand(i.b).payload(), Operand(i.c).payload());
        // A guarded pair of int32s runs the proven body here, its operands already decoded.
        let edge = quench_facts::fact_edge::FactEdge::at(quench_facts::fact_edge::EdgeEvent::Miss);
        if const { form_facts(FORM).guarded() } && (r.int(left, &edge).is_none() || r.int(right, &edge).is_none()) {
            sibling!(full, r, ip, view)
        }
        if const { form_facts(FORM).int32_constant && !form_facts(FORM).proven() } && r.int(left, &edge).is_none() {
            sibling!(full, r, ip, view)
        }
        let (left, right) = (Operand::new(OperandKind::Register, left), Operand::new(right_kind, right));
        let number = if const {
            form_facts(FORM).int32_operation
                || (OPERATOR as u32 >= quench_runtime::vm::operations::BINARY_OP_EXACT_ADD
                    && OPERATOR as u32 != quench_runtime::vm::operations::BINARY_OP_FLOAT_DIV)
        } {
            quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, i.a, left, right)
        } else {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right)
        };
        let Some(number) = number else { sibling!(full, r, ip, view) };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
        frame.general = false;
        if const { form_facts(FORM).int32_constant } {
            frame.reads = frame.reads.with_immediate(Value::integer(i.mode as u32 as i32));
        }
        frame.operands_int = true;
        match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view }),
            Step::Control(_) | Step::Unresolved => sibling!(full, r, ip, view),
        }
    }
}

script_handler! {
    /// The lane handler of a plain `Binary` of arithmetic operator `OPERATOR` (a `BinaryOperator`'s
    /// value) whose accumulator field is `ACC`: `generated_row`'s row with the operator a parameter of the
    /// instantiation rather than a field the row decodes and dispatches on. `FORM` (`OPERANDS_*`) states
    /// the operand kinds the view proved, so the row's operand tests fold, and whether an operand is an
    /// int32 constant, where the operation is `numeric::int32_binary_operation`'s, else
    /// `numeric::binary_operation`'s, over the record's own operands. Any step but a value hands the
    /// record to its generated row for good (`requicken`), which decides every operand pair.
    #[inline(never)]
    pub(crate) fn operator_row_full<OP: u16, ACC: u8, OPERATOR: u8, FORM: u8>(cx, r, ip, i, view) {
        let generic: LaneRow = lane_row!(generated_row; OP, ACC, FLAG_UNREAD);
        // SAFETY: `specialize_plain_operators` chose `FORM` from the record's own operand kinds.
        unsafe {
            if const { form_facts(FORM).left_register } {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
            }
            if const { form_facts(FORM).left_constant } {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Constant));
            }
            if const { form_facts(FORM).right_register } {
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
            }
            if const { form_facts(FORM).right_constant } {
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(quench_runtime::bytecode::OperandKind::Constant));
            }
        }
        // The guarded form: each register's int32 tag is tested here, once per execution; an int32 pair runs the
        // proven instance over the same record, and any other pair requickens the record to its general form for
        // good. The register kinds are asserted above.
        if const { form_facts(FORM).guarded() } {
            // SAFETY: both operands are registers (asserted above).
            let (left, right) = unsafe { (Operand(i.b).register_index().unwrap_unchecked(), Operand(i.c).register_index().unwrap_unchecked()) };
            let edge = quench_facts::fact_edge::FactEdge::at(quench_facts::fact_edge::EdgeEvent::Miss);
            if r.int(left, &edge).is_some() && r.int(right, &edge).is_some() {
                sibling!(lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_PROVEN>; OP, ACC, OPERATOR, OPERANDS_PROVEN).dispatch(), r, ip, view)
            }
            let general = lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS);
            requicken(cx, ip, general);
            sibling!(general.dispatch(), r, ip, view)
        }
        let (left, right) = (Operand(i.b), Operand(i.c));
        let number = if const { form_facts(FORM).int32_operation } {
            quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, i.a, left, right)
        } else {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right)
        };
        let Some(number) = number else {
            requicken(cx, ip, generic);
            sibling!(generic.dispatch(), r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
        // A Number form's refused operands (an int32 overflow, `a * k` past int32) widen to the next form
        // below, not to the VM's binary call-out: the frame's `binary` makes `step_number` answer every
        // refusal through the call-out inside the step (`general_operators`), before the widening runs.
        // The `ANY` form keeps it, as it has no widening of its own.
        if const { !form_facts(FORM).general } { frame.general = false; }
        // The int32 constant the view folded into the record's `mode` (`specialize_plain_operators`, which
        // installs this form only with it): an int32 the row knows as one, so its constant's load, bounds
        // test and tag test fold away.
        if const { form_facts(FORM).int32_constant } {
            frame.reads = frame.reads.with_immediate(Value::integer(i.mode as u32 as i32));
        }
        // The view's int32 kinds proved each register operand an int32 (`int_kinds`), which an
        // overflowing update of a speculative one retires before it writes a double.
        if const { form_facts(FORM).proven() } { frame.operands_int = true; }
        // A Number form completes a double, an int32 overflow and a `% 0` itself, so no miss sees them: it notes its
        // operand pair where the step left int32 (`note_unless_int32`), read before the step writes its register.
        // An int32 or proven form completes int32s only.
        let notes = const { form_facts(FORM).notes };
        let operands = if notes { crate::dispatch_fast::operand_feedback::row_operands(cx, r, i) } else { (Value::integer(0), Value::integer(0)) };
        match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => {
                if notes {
                    // A relation's result is a Boolean, which only its operands' tags decide.
                    let relation = const { binary_number_kind(OPERATOR as u32) == quench_runtime::staged::numeric::kind::RELATION_VALUE };
                    let result = if relation { operands.0 } else { Value::from_bits(value) };
                    // SAFETY: the record is this arithmetic record of the running view.
                    // An int32 pair notes nothing, so only a noted pair asks whether the kinds settled.
                    // SAFETY: as the note's.
                    if unsafe { crate::dispatch_fast::operand_feedback::note_unless_int32(cx, ip, operands, result) }
                        && unsafe { crate::dispatch_fast::operand_feedback::form_noted(cx, ip, const { form_facts(FORM).general }) }
                    {
                        const NOTED_REGISTERS: u8 = OPERANDS_REGISTERS | OPERANDS_NOTED;
                        const NOTED_REGISTER_CONSTANT: u8 = OPERANDS_REGISTER_CONSTANT | OPERANDS_NOTED;
                        const NOTED_CONSTANT_REGISTER: u8 = OPERANDS_CONSTANT_REGISTER | OPERANDS_NOTED;
                        const NOTED_ANY: u8 = OPERANDS_ANY | OPERANDS_NOTED;
                        let twin: LaneRow = if const { form_facts(FORM).twin == NOTED_REGISTERS } {
                            lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_REGISTERS>; OP, ACC, OPERATOR, NOTED_REGISTERS)
                        } else if const { form_facts(FORM).twin == NOTED_REGISTER_CONSTANT } {
                            lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_REGISTER_CONSTANT>; OP, ACC, OPERATOR, NOTED_REGISTER_CONSTANT)
                        } else if const { form_facts(FORM).twin == NOTED_CONSTANT_REGISTER } {
                            lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_CONSTANT_REGISTER>; OP, ACC, OPERATOR, NOTED_CONSTANT_REGISTER)
                        } else {
                            lane_row!(operator_row::<OP, ACC, OPERATOR, NOTED_ANY>; OP, ACC, OPERATOR, NOTED_ANY)
                        };
                        requicken(cx, ip, twin);
                    }
                }
                next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view })
            }
            Step::Control(_) | Step::Unresolved => {
                // An int32 form whose result left int32 (`h * 31` overflowing, a fraction) widens to
                // its Number form over the same operands, not to the generic row: only a pair the
                // Number form refuses too goes generic.
                // A proven form's result left int32: its checked Number form, over the same proven operands.
                let widened: LaneRow = if const { form_facts(FORM).widened == OPERANDS_REGISTERS } {
                    lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS)
                } else if const { form_facts(FORM).widened == OPERANDS_REGISTER_CONSTANT } {
                    lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT>; OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT)
                } else if const { form_facts(FORM).widened == OPERANDS_ANY } {
                    // An int32 constant's or a Number form's pair is no Number pair (a concatenation, a BigInt, a
                    // mixed relation): the any form, whose step asks the lane's pure binary (`binary_values`).
                    lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_ANY>; OP, ACC, OPERATOR, OPERANDS_ANY)
                } else {
                    // A pair the pure binary leaves too runs guest code: this execution takes the general step.
                    resume!(cx, general_step(cx, r, ip, view))
                };
                requicken(cx, ip, widened);
                sibling!(widened.dispatch(), r, ip, view)
            }
        }
    }
}

/// The `numeric::kind` of the operation `numeric::binary_operation` (and `int32_binary_operation`) builds for
/// `operator`, read off the shared operator tables, so a row whose operator is static instantiates only that arm
/// of the Number step (`numeric::step_of`) rather than every arm: `returning_operator_row` had 110 instances of
/// about 14 KB each that a line shift in a widely inlined helper re-codegened. `ANY` for an operator no Number
/// operation denotes.
pub(crate) const fn binary_number_kind(operator: u32) -> u128 {
    use quench_runtime::staged::{numeric::{ArithmeticMode, kind}, op_kind::KindGroup};
    use quench_runtime::vm::operations::{
        BINARY_OP_FLOOR_REMAINDER, BINARY_OP_INT64_AND, BINARY_OP_INT64_OR, BINARY_OP_INT64_XOR,
        NumberBitwise, NumberRelation, binary_operator as code,
    };
    if ArithmeticMode::from_operator(operator).is_some() {
        <kind::Arithmetic_ as KindGroup>::MASK
    } else if operator == code::Remainder || operator == BINARY_OP_FLOOR_REMAINDER {
        <kind::Remainder_ as KindGroup>::MASK
    } else if NumberBitwise::from_operator(operator).is_some()
        || matches!(
            operator,
            BINARY_OP_INT64_AND | BINARY_OP_INT64_OR | BINARY_OP_INT64_XOR
        )
    {
        <kind::Bitwise_ as KindGroup>::MASK
    } else if NumberRelation::from_operator(operator).is_some() {
        <kind::RelationValue_ as KindGroup>::MASK
    } else {
        <kind::Any_ as KindGroup>::MASK
    }
}
/// The Number step of a row whose binary operator `OPERATOR` is static: only the arm `binary_number_kind` names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_binary_number<
    const OPERATOR: u8,
    S: quench_runtime::staged::NumericStage,
    F: quench_runtime::staged::ArithFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    number: NumberOperation,
) -> Step<S::Word, F::Control> {
    use quench_runtime::staged::numeric::{kind, step_of};
    use quench_runtime::staged::op_kind::KindGroup;
    if const { binary_number_kind(OPERATOR as u32) == <kind::Arithmetic_ as KindGroup>::MASK } {
        step_of::<kind::Arithmetic_, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == <kind::Remainder_ as KindGroup>::MASK } {
        step_of::<kind::Remainder_, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == <kind::Bitwise_ as KindGroup>::MASK } {
        step_of::<kind::Bitwise_, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == <kind::RelationValue_ as KindGroup>::MASK } {
        step_of::<kind::RelationValue_, S, F>(stage, frame, number)
    } else {
        step_of::<kind::Any_, S, F>(stage, frame, number)
    }
}

#[cfg(test)]
mod binary_number_kind_tests {
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::op_kind::KindGroup;
    use quench_runtime::staged::{NumberOperation, numeric};
    use quench_runtime::vm::operations::LAST_BINARY_OPERATOR;

    /// `binary_number_kind` names the variant `binary_operation` builds, for every operator code.
    #[test]
    fn names_the_variant_binary_operation_builds() {
        for operator in 0..=LAST_BINARY_OPERATOR {
            let built =
                numeric::binary_operation(operator, 0, Operand::register(1), Operand::register(2));
            let expected = match built {
                Some(NumberOperation::Arithmetic(_)) => <numeric::kind::Arithmetic_ as KindGroup>::MASK,
                Some(NumberOperation::Remainder(_)) => <numeric::kind::Remainder_ as KindGroup>::MASK,
                Some(NumberOperation::Bitwise(_)) => <numeric::kind::Bitwise_ as KindGroup>::MASK,
                Some(NumberOperation::RelationValue(_)) => <numeric::kind::RelationValue_ as KindGroup>::MASK,
                Some(_) => panic!("operator {operator}: unexpected variant"),
                None => <numeric::kind::Any_ as KindGroup>::MASK,
            };
            assert_eq!(
                super::super::binary_number_kind(operator),
                expected,
                "operator {operator}"
            );
        }
    }
}
