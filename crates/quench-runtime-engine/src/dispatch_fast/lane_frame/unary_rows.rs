//! The unary rows whose operator the record fixes (`+x`, `-x`, a template or `+` chain's string part), so
//! the row neither decodes nor dispatches on it, and builds no general frame for an operand the VM's pure
//! unary decides in place.

use super::*;
use quench_runtime::staged::numeric::UnaryOperation;

/// The unary operation the record makes in place, or `None` where the generated row takes the record.
fn fixed_unary_step<const OP: u16, const OPERATOR: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    if let Some(resumed) = number_unary_step::<OP, OPERATOR>(cx, r, ip, i, view) {
        return Some(resumed);
    }
    pure_unary_step::<OPERATOR>(cx, r, ip, i, view)
}

/// The Number operator the record names, run by the staged Number row with no general call-out, or `None` where
/// the operator is no Number operator or the row leaves the operand to the VM.
fn number_unary_step<const OP: u16, const OPERATOR: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    let (operation, mode) =
        quench_runtime::staged::ArithmeticMode::unary_from_operator(OPERATOR as u32)?;
    let number = NumberOperation::Unary(UnaryOperation {
        destination: Register::from_raw(i.a),
        source: Operand::register(Register::from_raw(i.b & Operand::PAYLOAD_MASK)),
        operation,
        domain: quench_runtime::staged::Domain::Int32,
        mode,
    });
    let mut stage = read_stage(cx);
    let mut frame = operator_frame::<OP, ACC_NONE>(cx, r, ip, view, false);
    frame.general = false;
    let step = quench_runtime::staged::numeric::step_of::<
        quench_runtime::staged::numeric::kind::Unary_,
        _,
        _,
    >(&mut stage, &mut frame, number);
    match step {
        Step::Value(value) => Some(Resumed::At(
            r,
            following(ip),
            Carried {
                acc: Slot::of(Value::from_bits(value)),
                ..view
            },
        )),
        _ => None,
    }
}

/// The pure unary of the record: a string part is its operand where its ToString is pure (`Vm::pure_string_part`),
/// and every other operator the VM's pure unary decides (`unary_values`).
fn pure_unary_step<const OPERATOR: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    let source = r.get(Register::from_raw(i.b));
    // SAFETY: the running lane's context, live for the row.
    let string_part = const {
        OPERATOR as u32 == quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE
            || OPERATOR as u32 == quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING
    };
    let value = if string_part {
        unsafe { vm(cx) }.pure_string_part(source)
    } else {
        unsafe { crate::dispatch_fast::unary_values::unary_values(cx, OPERATOR as u32, source) }
    };
    match value {
        Some(value) => {
            r.set(Register::from_raw(i.a), value);
            Some(Resumed::At(
                r,
                following(ip),
                Carried {
                    acc: Slot::of(value),
                    ..view
                },
            ))
        }
        None => None,
    }
}

miss_projection! { @raw
    /// A plain `Unary` of operator `OPERATOR` whose source is a register. A Number operator runs the
    /// staged Number row with no general call-out, so its frame keeps to registers; an operand it leaves,
    /// and every operand of a string-part operator, takes the VM's pure unary (`unary_values`) directly.
    /// What that leaves too (a conversion that runs guest code) takes the record's generated row.
    pub(crate) fn fixed_unary_row<OP: u16, OPERATOR: u8>(cx, r, ip, i, view)
        chain [ let Some(resumed) = fixed_unary_step::<OP, OPERATOR>(cx, r, ip, i, view), else sibling!(generated_row!(OP, ACC_NONE, FLAG_UNREAD, false)); resume resumed ]
}
