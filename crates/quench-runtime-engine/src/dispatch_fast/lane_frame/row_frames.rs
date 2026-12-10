//! The frame a generated row steps over: the window scope, the frame of each row, and the generic binary.

use super::*;

/// The window scope `FLAG` reads through (`ScopeReads`), for a row of a window whose names resolve
/// through its scope; `None` for any other row. The closure's function and window register count are
/// the record's (`environment_window_fields`), which a name or store row does not read.
#[inline(always)]
pub(super) fn scope_reads<const FLAG: u8>(
    cx: *mut LaneContext,
    ip: super::super::Ip,
    i: &LaneInstruction,
) -> Option<ScopeReads> {
    if !matches!(
        FLAG,
        FLAG_SCOPE | FLAG_SCOPE_ENVIRONMENT | FLAG_WINDOW_CLOSURE
    ) {
        return None;
    }
    let (function, window) = super::super::environment_window_fields(i);
    let closure: unsafe fn(*mut (), Registers, super::super::Ip, u32, u16) -> Option<Value> =
        if FLAG == FLAG_WINDOW_CLOSURE {
            super::super::window_closure_into
        } else {
            super::super::scoped_names::scoped_closure_into
        };
    Some(ScopeReads {
        context: cx.cast(),
        ip,
        function: function as u32,
        window,
        site: i.c,
        name: super::super::scoped_names::scoped_name_into,
        store: super::super::scoped_names::scoped_store_into,
        local: super::super::scoped_names::scoped_local_store_into,
        closure,
    })
}

/// The frame `generated_row` steps opcode `OP`'s row over: the register file and the carried view, and
/// the running frame's local slots where the row is a local one (`Decoder::Local`).
/// The carried accumulator stands for the record's field B alone (`LaneFrame::accumulated`).
#[inline(always)]
pub(super) fn row_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame {
        accumulated: accumulated_register::<OP, ACC>(i),
        ..row_frame_of::<OP, ACC, FLAG>(cx, r, ip, i, view)
    }
}

/// The register the carried accumulator stands for in opcode `OP`'s record `i` (`LaneFrame::accumulated`):
/// field B's register as the row decodes it where `ACC` is `ACC_B` (an operand or a field base names its
/// register within its encoding), `NO_ACCUMULATOR` elsewhere.
#[inline(always)]
pub(super) fn accumulated_register<const OP: u16, const ACC: u8>(i: &LaneInstruction) -> u16 {
    use quench_runtime::bytecode::FieldLayout as L;
    if ACC != ACC_B {
        return NO_ACCUMULATOR;
    }
    match LaneFields::<OP>::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::B) {
        L::Operand | L::NumericIndexOperand => quench_runtime::bytecode::Operand(i.b).register_index(),
        L::FieldBase => quench_runtime::bytecode::FieldBase(i.b).register_index(),
        _ => Some(i.b),
    }
    .unwrap_or(NO_ACCUMULATOR)
}

/// A generic row's pure binary (`binary_values`), out of line: inlined, it grew the frame of a fused loop test's hot path.
#[inline(never)]
pub(super) unsafe fn generic_binary_values(
    context: *mut (),
    operator: u32,
    left: Value,
    right: Value,
) -> Option<Value> {
    unsafe { super::super::binary_values(context.cast(), operator, left, right) }
}

/// A row's pure unary (`unary_values`), out of line as its binary is (`generic_binary_values`).
#[inline(never)]
pub(super) unsafe fn generic_unary_values(context: *mut (), operator: u32, operand: Value) -> Option<Value> {
    unsafe { crate::dispatch_fast::unary_values(context.cast(), operator, operand) }
}
