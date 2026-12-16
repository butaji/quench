//! The frame a generated row steps over: the window scope, the frame of each row, and the generic binary.

use super::*;

/// The window scope `FLAG` reads through (`ScopeReads`), for a row of a window whose names resolve
/// through its scope; `None` for any other row. The closure's function and window register count are
/// the record's (`environment_window_fields`), which a name or store row does not read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    Some(ScopeReads {
        context: cx,
        ip,
        function: function as u32,
        window,
        site: i.c,
        window_closure: FLAG == FLAG_WINDOW_CLOSURE,
    })
}

/// The value a row's allocation makes (`Frame::allocate_value`): a window's closure over the window's scope
/// (`ScopeReads::closure`), else the value made in the lane context (`allocation_in_lane`).
///
/// # Safety
/// `cx` is the running lane's context, and `scope`, when present, was read for the running record.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn allocation_value(
    scope: Option<ScopeReads>,
    cx: *mut LaneContext,
    registers: Registers,
    allocation: Allocation,
) -> Option<Value> {
    match (scope, &allocation) {
        (Some(scope), Allocation::Closure { .. }) => unsafe {
            if scope.window_closure {
                crate::dispatch_fast::window_closure_into(
                    scope.context,
                    registers,
                    scope.ip,
                    scope.function,
                    scope.window,
                )
            } else {
                crate::dispatch_fast::scoped_names::scoped_closure_into(
                    scope.context,
                    registers,
                    scope.ip,
                    scope.function,
                    scope.window,
                )
            }
        },
        _ => unsafe { allocation_in_lane(cx, registers, allocation) },
    }
}

/// The frame `generated_row` steps opcode `OP`'s row over: the register file and the carried view, and
/// the running frame's local slots where the row is a local one (`Decoder::Local`).
/// The carried accumulator stands for the record's field B alone (`LaneFrame::accumulated`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn accumulated_register<const OP: u16, const ACC: u8>(i: &LaneInstruction) -> u16 {
    use quench_runtime::bytecode::FieldLayout as L;
    if ACC != ACC_B {
        return NO_ACCUMULATOR;
    }
    match LaneFields::<OP>::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::B) {
        L::Operand | L::NumericIndexOperand => {
            quench_runtime::bytecode::Operand(i.b).register_index()
        }
        L::FieldBase => quench_runtime::bytecode::FieldBase(i.b).register_index(),
        _ => Some(Register::from_raw(i.b)),
    }
    .map_or(NO_ACCUMULATOR, Register::raw)
}

/// A generic row's pure binary (`binary_values`), out of line: inlined, it grew the frame of a fused loop test's hot path.
#[inline(never)]
pub(super) unsafe fn generic_binary_values(
    cx: *mut LaneContext,
    operator: u32,
    left: Value,
    right: Value,
) -> Option<Value> {
    unsafe { super::super::binary_values(cx, operator, left, right) }
}

/// A row's pure unary (`unary_values`), out of line as its binary is (`generic_binary_values`).
#[inline(never)]
pub(super) unsafe fn generic_unary_values(
    context: *mut LaneContext,
    operator: u32,
    operand: Value,
) -> Option<Value> {
    unsafe { crate::dispatch_fast::unary_values(context, operator, operand) }
}
