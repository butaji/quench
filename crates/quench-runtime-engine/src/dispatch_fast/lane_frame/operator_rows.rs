//! Operator rows: the arithmetic and returning operator instances, and the Number step of a fixed operator.

use super::*;
use quench_runtime::bytecode::OperandKind;
use quench_runtime::staged::numeric::RelationValueOperation;

script_handler! {
    /// The lane handler of a returning `Binary` of arithmetic operator `OPERATOR` (a `BinaryOperator`'s
    /// value) on a register and a constant, at leaf form `LEAF`, whose RETURN parameter is `MISS`
    /// (`protocol_misses::operator_return_code`). The operator is static, so the row builds the staged
    /// `Binary` operation directly (`numeric::int32_binary_operation` where the record's constant is an
    /// int32 `INT32`, else `numeric::binary_operation`): the left operand is the record's register, the
    /// right one its constant, which the record's immediate (the operator field) no longer holds, so the
    /// frame's reads answer it from the record's own constant word. It runs over the frame `returning_row`
    /// runs over, and completes the activation with its value. Any other step, and a record whose flags
    /// are not exactly the return, takes the record's protocol miss (`protocol_miss`), which completes the
    /// value itself.
    pub(crate) fn returning_operator_row<OP: u16, OPERATOR: u8, LEAF: u8, INT32: bool, MISS: u16>(cx, r, ip, i, view) {
        if i.a & !quench_runtime::bytecode::REGISTER_MASK != quench_runtime::bytecode::RETURN_REGISTER {
            sibling!(cx, const { protocol_miss(MISS) }.dispatch(), r, ip, view)
        }
        let destination = i.a & quench_runtime::bytecode::REGISTER_MASK;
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
            sibling!(cx, const { protocol_miss(MISS) }.dispatch(), r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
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
            Step::Control(_) | Step::Unresolved => sibling!(cx, const { protocol_miss(MISS) }.dispatch(), r, ip, view),
        }
    }
}

/// The activation completed with the value its returning record made (`returning_operator_row` and its miss).
#[inline(always)]
fn returned_in_lane<const LEAF: u8>(cx: *mut LaneContext, ip: Ip, value: Value) -> Resumed {
    by_leaf!(
        LEAF,
        |L| super::super::complete_plain_activation_in_lane::<L>(cx, value)
    )
    .unwrap_or_else(|| super::super::return_value_general_in_lane(cx, ip, value))
}

script_handler! {
    /// The miss of a returning constant-right `Binary` of arithmetic operator `OPERATOR`
    /// (`returning_operator_row`), whose Number row declined its operands: the same staged row in
    /// Float64 with the VM's pure binary operator (`binary_values`) answering what the words leave,
    /// so an int32 overflow widens, other Numbers, a concatenation and BigInts complete the activation
    /// in the lane. A pair the pure operator leaves (a conversion that runs guest code) exits.
    #[inline(never)]
    pub(crate) fn returning_operator_miss<OPERATOR: u32, LEAF: u8>(cx, r, ip, i, view) {
        let destination = i.a & quench_runtime::bytecode::REGISTER_MASK;
        let left = Operand::register(i.b & Operand::PAYLOAD_MASK);
        let right = Operand::constant(0).expect("constant index 0 fits an operand");
        let Some(number) = quench_runtime::staged::numeric::binary_operation(OPERATOR, destination, left, right) else {
            return exit(ip);
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = operator_frame::<{ quench_runtime::bytecode::BINARY_ROW as u16 }, ACC_NONE>(cx, r, ip, view, false);
        frame.reads = Reads::of_jump(cx, Some(i.constant()));
        match quench_runtime::staged::numeric::step_of::<{ quench_runtime::staged::numeric::kind::ANY }, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => {
                let value = Value::from_bits(value);
                let value = if OPERATOR >= quench_runtime::vm::operations::BINARY_OP_EXACT_ADD {
                    value
                } else {
                    value.as_number().map_or(value, Value::number)
                };
                resume!(cx, returned_in_lane::<LEAF>(cx, ip, value))
            }
            Step::Control(_) | Step::Unresolved => exit(ip),
        }
    }
}

script_handler! {
    /// An equality `Binary` (`==`, `!=`, `===`, `!==`, `equality_row_of`): the staged Equality row
    /// (`generic::decide` over the words, else the VM's equality), so a test against `null`, `undefined`,
    /// a Boolean or an object stays in the lane as a Number pair does.
    #[inline(never)]
    pub(crate) fn equality_row<OP: u16, ACC: u8>(cx, r, ip, i, view) {
        let Some(operation) = Operation::decode_equality(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))) else {
            sibling!(cx, general_step_in_lane, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
        match quench_runtime::staged::step_of::<{ quench_runtime::staged::op_kind::EQUALITY }, _, _>(&mut stage, &mut frame, operation) {
            Step::Value(value) => next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view }),
            Step::Control(_) | Step::Unresolved => sibling!(cx, general_step_in_lane, r, ip, view),
        }
    }
}

/// `operator_row`'s operand forms: any operands (`binary_operation`); two registers; a register and a
/// constant on the right; a register and an int32 constant on the right; an int32 constant with any
/// other operand (`int32_binary_operation` for the two int32 forms).
pub(crate) const OPERANDS_ANY: u8 = 0;
pub(crate) const OPERANDS_REGISTERS: u8 = 1;
pub(crate) const OPERANDS_REGISTER_CONSTANT: u8 = 2;
pub(crate) const OPERANDS_REGISTER_INT32: u8 = 3;
pub(crate) const OPERANDS_INT32: u8 = 4;
/// Two registers the view's int32 kinds prove int32s (`int_kinds`): read with no tag test.
pub(crate) const OPERANDS_PROVEN: u8 = 5;
/// A register the view's int32 kinds prove an int32 and an int32 constant on the right.
pub(crate) const OPERANDS_PROVEN_INT32: u8 = 6;
/// Two registers the view did not prove: their int32 tags are tested once per execution, and a pair of
/// int32s runs the `OPERANDS_PROVEN` body in place; any other pair requickens the record to `OPERANDS_REGISTERS` for good.
pub(crate) const OPERANDS_GUARDED: u8 = 7;
/// Two registers guarded as doubles: their double tags are tested once per execution and run the
/// float64 Number step with no stack frame; any other pair requickens to `OPERANDS_REGISTERS`.
pub(crate) const OPERANDS_FLOAT64: u8 = 8;
/// A float64 constant folded into `record.mode` on the left and a register guarded as double on the right.
pub(crate) const OPERANDS_FLOAT64_CONST_LEFT: u8 = 9;
/// A register guarded as double on the left and a float64 constant folded into `record.mode` on the right.
pub(crate) const OPERANDS_REGISTER_FLOAT64: u8 = 10;

script_handler! {
    /// `operator_row_full`'s steady entry, the handler a record installs: a guarded float64 pair, or an
    /// int32 form whose register needs at most `ACC_B`, runs with no stack frame; every other form, operand
    /// pair or step outcome runs `operator_row_full` over the same record.
    pub(crate) fn operator_row<OP: u16, ACC: u8, OPERATOR: u8, FORM: u8>(cx, r, ip, i, view) {
        let full: Handler = operator_row_full::<OP, ACC, OPERATOR, FORM>;
        if const { (FORM == OPERANDS_FLOAT64 || FORM == OPERANDS_FLOAT64_CONST_LEFT || FORM == OPERANDS_REGISTER_FLOAT64) && (ACC == ACC_NONE || ACC == ACC_B) } {
            let (left, right) = if const { FORM == OPERANDS_FLOAT64 } {
                // SAFETY: `specialize_plain_operators` chose `OPERANDS_REGISTERS` / `OPERANDS_GUARDED` for register pairs.
                unsafe {
                    std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Register));
                    std::hint::assert_unchecked(Operand(i.c).kind() == Some(OperandKind::Register));
                }
                let (left, right) = (Operand(i.b).payload(), Operand(i.c).payload());
                if !read::<ACC, ACC_B>(r, left, view).is_double() || !r.get(right).is_double() {
                    sibling!(cx, full, r, ip, view)
                }
                (Operand::register(left), Operand::register(right))
            } else if const { FORM == OPERANDS_FLOAT64_CONST_LEFT } {
                // SAFETY: `specialize_plain_operators` chose `OPERANDS_FLOAT64_CONST_LEFT` for `(Constant, Register)`.
                unsafe { std::hint::assert_unchecked(Operand(i.c).kind() == Some(OperandKind::Register)) };
                let right = Operand(i.c).payload();
                if !r.get(right).is_double() {
                    sibling!(cx, full, r, ip, view)
                }
                (Operand::constant(0).expect("constant index 0 fits an operand"), Operand::register(right))
            } else {
                // SAFETY: `specialize_plain_operators` chose `OPERANDS_REGISTER_FLOAT64` for `(Register, Constant)`.
                unsafe { std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Register)) };
                let left = Operand(i.b).payload();
                if !read::<ACC, ACC_B>(r, left, view).is_double() {
                    sibling!(cx, full, r, ip, view)
                }
                (Operand::register(left), Operand::constant(0).expect("constant index 0 fits an operand"))
            };
            let Some(number) = quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right) else {
                sibling!(cx, full, r, ip, view)
            };
            let mut stage = Concrete::new(std::ptr::null());
            let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
            frame.reads = if const { FORM == OPERANDS_FLOAT64 } {
                Reads::NONE
            } else {
                Reads::NONE.with_immediate(Value::from_bits(i.mode))
            };
            frame.general = false;
            frame.operands_float = true;
            match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
                Step::Value(value) => next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view }),
                Step::Control(_) | Step::Unresolved => sibling!(cx, full, r, ip, view),
            }
        }
        if const { !(ACC == ACC_NONE || ACC == ACC_B) || !(FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN || FORM == OPERANDS_PROVEN_INT32 || FORM == OPERANDS_GUARDED) } {
            sibling!(cx, full, r, ip, view)
        }
        let right_kind = if const { FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN_INT32 } {
            OperandKind::Constant
        } else {
            OperandKind::Register
        };
        // SAFETY: as above; stated too, so the payloads' masks fold where LLVM keeps the assumption.
        unsafe { std::hint::assert_unchecked(Operand(i.b).kind() == Some(OperandKind::Register)) };
        let (left, right) = (Operand(i.b).payload(), Operand(i.c).payload());
        let edge = quench_runtime::staged::FactEdge::at(quench_runtime::staged::EdgeEvent::Miss);
        if const { FORM == OPERANDS_GUARDED }
            && ((if const { ACC == ACC_B } { read::<ACC, ACC_B>(r, left, view).as_int().is_none() } else { r.int(left, &edge).is_none() })
                || r.int(right, &edge).is_none())
        {
            sibling!(cx, full, r, ip, view)
        }
        if const { FORM == OPERANDS_REGISTER_INT32 }
            && (if const { ACC == ACC_B } { read::<ACC, ACC_B>(r, left, view).as_int().is_none() } else { r.int(left, &edge).is_none() })
        {
            sibling!(cx, full, r, ip, view)
        }
        let (left, right) = (Operand::new(OperandKind::Register, left), Operand::new(right_kind, right));
        let proven = const { FORM == OPERANDS_PROVEN || FORM == OPERANDS_GUARDED };
        let exact_int = const {
            OPERATOR as u32 >= quench_runtime::vm::operations::BINARY_OP_EXACT_ADD
                && OPERATOR as u32 != quench_runtime::vm::operations::BINARY_OP_FLOAT_DIV
        };
        let number = if proven && !exact_int {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right)
        } else {
            quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, i.a, left, right)
        };
        let Some(number) = number else { sibling!(cx, full, r, ip, view) };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
        frame.general = false;
        frame.reads = if proven { Reads::NONE } else { Reads::NONE.with_immediate(Value::integer(i.mode as u32 as i32)) };
        frame.operands_int = true;
        match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view }),
            Step::Control(_) | Step::Unresolved => sibling!(cx, full, r, ip, view),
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
    // HAND-WRITTEN [Operation Number; dispatches per opcode or row]
    // Why: dispatches the operator form by hand (registers, constant, int32, proven, guarded) and picks the Number operation
    // Delete by: a staged Number row per operand form should be selected by decode, with operand kinds carried by an edge fact at publish
    #[inline(never)]
    pub(crate) fn operator_row_full<OP: u16, ACC: u8, OPERATOR: u8, FORM: u8>(cx, r, ip, i, view) {
        let generic: LaneRow = lane_row!(generated_row; OP, ACC, FLAG_UNREAD);
        // SAFETY: `specialize_plain_operators` chose `FORM` from the record's own operand kinds.
        unsafe {
            if const { FORM == OPERANDS_REGISTERS || FORM == OPERANDS_REGISTER_CONSTANT || FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN || FORM == OPERANDS_PROVEN_INT32 || FORM == OPERANDS_GUARDED || FORM == OPERANDS_FLOAT64 || FORM == OPERANDS_REGISTER_FLOAT64 } {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
            }
            if const { FORM == OPERANDS_REGISTERS || FORM == OPERANDS_PROVEN || FORM == OPERANDS_GUARDED || FORM == OPERANDS_FLOAT64 || FORM == OPERANDS_FLOAT64_CONST_LEFT } {
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
            }
            if const { FORM == OPERANDS_FLOAT64_CONST_LEFT } {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Constant));
            }
            if const { FORM == OPERANDS_REGISTER_CONSTANT || FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN_INT32 || FORM == OPERANDS_REGISTER_FLOAT64 } {
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(quench_runtime::bytecode::OperandKind::Constant));
            }
        }
        if const { FORM == OPERANDS_FLOAT64 || FORM == OPERANDS_FLOAT64_CONST_LEFT || FORM == OPERANDS_REGISTER_FLOAT64 } {
            let general = if const { FORM == OPERANDS_FLOAT64 } {
                lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS)
            } else if const { FORM == OPERANDS_FLOAT64_CONST_LEFT } {
                lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_ANY>; OP, ACC, OPERATOR, OPERANDS_ANY)
            } else {
                lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT>; OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT)
            };
            requicken(cx, ip, general);
            sibling!(cx, general.dispatch(), r, ip, view)
        }
        // The guarded form: int32 pairs stay proven (for `ACC_NONE`), float64 arithmetic pairs requicken to
        // `OPERANDS_FLOAT64`, and any other pair requickens to `OPERANDS_REGISTERS`.
        if const { FORM == OPERANDS_GUARDED } {
            // SAFETY: both operands are registers (asserted above).
            let (left, right) = unsafe { (Operand(i.b).register_index().unwrap_unchecked(), Operand(i.c).register_index().unwrap_unchecked()) };
            let edge = quench_runtime::staged::FactEdge::at(quench_runtime::staged::EdgeEvent::Miss);
            if const { ACC == ACC_NONE } && r.int(left, &edge).is_some() && r.int(right, &edge).is_some() {
                sibling!(cx, lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_PROVEN>; OP, ACC, OPERATOR, OPERANDS_PROVEN).dispatch(), r, ip, view)
            }
            let left_val = read::<ACC, ACC_B>(r, left, view);
            let right_val = r.get(right);
            if const { binary_number_kind(OPERATOR as u32) == quench_runtime::staged::numeric::kind::ARITHMETIC }
                && left_val.is_double()
                && right_val.is_double()
            {
                if crate::dispatch_fast::operand_feedback::recorded(cx) {
                    // SAFETY: `ip` is this arithmetic record of the running view.
                    unsafe { crate::dispatch_fast::operand_feedback::note_operands(cx, ip, left_val, right_val) };
                }
                let float_row = lane_row!(operator_row::<OP, ACC, OPERATOR, OPERANDS_FLOAT64>; OP, ACC, OPERATOR, OPERANDS_FLOAT64);
                requicken(cx, ip, float_row);
                sibling!(cx, float_row.dispatch(), r, ip, view)
            }
            let general = lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS);
            requicken(cx, ip, general);
            sibling!(cx, general.dispatch(), r, ip, view)
        }
        let (left, right) = (Operand(i.b), Operand(i.c));
        let number = if const { FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_INT32 || FORM == OPERANDS_PROVEN_INT32 } {
            quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, i.a, left, right)
        } else {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right)
        };
        let Some(number) = number else {
            requicken(cx, ip, generic);
            sibling!(cx, generic.dispatch(), r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = operator_frame::<OP, ACC>(cx, r, ip, view, false);
        // A Number form's refused operands (an int32 overflow, `a * k` past int32) widen to the next form
        // below, not to the VM's binary call-out: the frame's `binary` makes `step_number` answer every
        // refusal through the call-out inside the step (`general_operators`), before the widening runs.
        // The `ANY` form keeps it, as it has no widening of its own.
        if const { FORM != OPERANDS_ANY } { frame.general = false; }
        // The int32 constant the view folded into the record's `mode` (`specialize_plain_operators`, which
        // installs this form only with it): an int32 the row knows as one, so its constant's load, bounds
        // test and tag test fold away.
        if const { FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN_INT32 } {
            frame.reads = frame.reads.with_immediate(Value::integer(i.mode as u32 as i32));
        }
        // The view's int32 kinds proved each register operand an int32 (`int_kinds`), which an
        // overflowing update of a speculative one retires before it writes a double.
        if const { FORM == OPERANDS_PROVEN || FORM == OPERANDS_PROVEN_INT32 } { frame.operands_int = true; }
        // A Number form completes a double, an int32 overflow and a `% 0` itself, so no miss sees them: it notes its
        // operand pair where the step left int32 (`note_unless_int32`), read before the step writes its register.
        // An int32 or proven form completes int32s only.
        let notes = const { FORM == OPERANDS_REGISTERS || FORM == OPERANDS_REGISTER_CONSTANT || FORM == OPERANDS_ANY }
            && crate::dispatch_fast::operand_feedback::recorded(cx);
        let operands = if notes { crate::dispatch_fast::operand_feedback::row_operands(cx, r, i) } else { (Value::integer(0), Value::integer(0)) };
        match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => {
                if notes {
                    // A relation's result is a Boolean, which only its operands' tags decide.
                    let relation = const { binary_number_kind(OPERATOR as u32) == quench_runtime::staged::numeric::kind::RELATION_VALUE };
                    let result = if relation { operands.0 } else { Value::from_bits(value) };
                    // SAFETY: the record is this arithmetic record of the running view.
                    unsafe { crate::dispatch_fast::operand_feedback::note_unless_int32(cx, ip, operands, result) };
                }
                next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view })
            }
            Step::Control(_) | Step::Unresolved => {
                // An int32 form whose result left int32 (`h * 31` overflowing, a fraction) widens to
                // its Number form over the same operands, not to the generic row: only a pair the
                // Number form refuses too goes generic.
                // A proven form's result left int32: its checked Number form, over the same proven operands.
                let widened: LaneRow = if const { FORM == OPERANDS_PROVEN } {
                    lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>; OP, ACC, OPERATOR, OPERANDS_REGISTERS)
                } else if const { FORM == OPERANDS_PROVEN_INT32 || FORM == OPERANDS_REGISTER_INT32 } {
                    lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT>; OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT)
                } else if const { FORM != OPERANDS_ANY } {
                    // An int32 constant's or a Number form's pair is no Number pair (a concatenation, a BigInt, a
                    // mixed relation): the any form, whose step asks the lane's pure binary (`binary_values`).
                    lane_row!(operator_row_full::<OP, ACC, OPERATOR, OPERANDS_ANY>; OP, ACC, OPERATOR, OPERANDS_ANY)
                } else {
                    // A pair the pure binary leaves too runs guest code: this execution takes the general step.
                    resume!(cx, general_step(cx, r, ip, view))
                };
                requicken(cx, ip, widened);
                sibling!(cx, widened.dispatch(), r, ip, view)
            }
        }
    }
}

/// The `numeric::kind` of the operation `numeric::binary_operation` (and `int32_binary_operation`) builds for
/// `operator`, read off the shared operator tables, so a row whose operator is static instantiates only that arm
/// of the Number step (`numeric::step_of`) rather than every arm: `returning_operator_row` had 110 instances of
/// about 14 KB each that a line shift in a widely inlined helper re-codegened. `ANY` for an operator no Number
/// operation denotes.
pub(crate) const fn binary_number_kind(operator: u32) -> u8 {
    use quench_runtime::staged::numeric::kind;
    use quench_runtime::vm::operations::{
        BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB, BINARY_OP_FLOAT_DIV,
        BINARY_OP_FLOOR_REMAINDER, binary_operator as code,
    };
    macro_rules! arithmetic {
        ($($operation:ident => $operator:ident, $a:ident, $b:ident, $c:tt, $d:ident, $e:ident, $f:ident;)+) => { false $(|| operator == code::$operator)+ };
    }
    macro_rules! bitwise {
        ($($operation:ident => $operator:ident, $a:ident, $b:literal;)+) => { false $(|| operator == code::$operator)+ };
    }
    macro_rules! relation {
        ($($relation:ident => [$($operator:ident $symbol:literal),+ $(,)?], $a:ident;)+) => { false $($(|| operator == code::$operator)+)+ };
    }
    if quench_runtime::number_arithmetic_rows!(arithmetic)
        || matches!(
            operator,
            BINARY_OP_EXACT_ADD | BINARY_OP_EXACT_SUB | BINARY_OP_EXACT_MUL | BINARY_OP_FLOAT_DIV
        )
    {
        kind::ARITHMETIC
    } else if operator == code::Remainder || operator == BINARY_OP_FLOOR_REMAINDER {
        kind::REMAINDER
    } else if quench_runtime::number_bitwise_rows!(bitwise) {
        kind::BITWISE
    } else if quench_runtime::number_relation_rows!(relation) {
        kind::RELATION_VALUE
    } else {
        kind::ANY
    }
}
/// The Number step of a row whose binary operator `OPERATOR` is static: only the arm `binary_number_kind` names.
#[inline(always)]
pub(super) fn step_binary_number<
    const OPERATOR: u8,
    S: quench_runtime::staged::NumericStage,
    F: quench_runtime::staged::ArithFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    number: NumberOperation,
) -> Step<S::Word, F::Control> {
    use quench_runtime::staged::numeric::{kind, step_of};
    if const { binary_number_kind(OPERATOR as u32) == kind::ARITHMETIC } {
        step_of::<{ kind::ARITHMETIC }, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == kind::REMAINDER } {
        step_of::<{ kind::REMAINDER }, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == kind::BITWISE } {
        step_of::<{ kind::BITWISE }, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == kind::RELATION_VALUE } {
        step_of::<{ kind::RELATION_VALUE }, S, F>(stage, frame, number)
    } else {
        step_of::<{ kind::ANY }, S, F>(stage, frame, number)
    }
}

#[cfg(test)]
mod binary_number_kind_tests {
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::{NumberOperation, numeric};
    use quench_runtime::vm::operations::LAST_BINARY_OPERATOR;

    /// `binary_number_kind` names the variant `binary_operation` builds, for every operator code.
    #[test]
    fn names_the_variant_binary_operation_builds() {
        for operator in 0..=LAST_BINARY_OPERATOR {
            let built =
                numeric::binary_operation(operator, 0, Operand::register(1), Operand::register(2));
            let expected = match built {
                Some(NumberOperation::Arithmetic(_)) => numeric::kind::ARITHMETIC,
                Some(NumberOperation::Remainder(_)) => numeric::kind::REMAINDER,
                Some(NumberOperation::Bitwise(_)) => numeric::kind::BITWISE,
                Some(NumberOperation::RelationValue(_)) => numeric::kind::RELATION_VALUE,
                Some(_) => panic!("operator {operator}: unexpected variant"),
                None => numeric::kind::ANY,
            };
            assert_eq!(
                super::super::binary_number_kind(operator),
                expected,
                "operator {operator}"
            );
        }
    }
}
