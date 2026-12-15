//! dispatch_fast: local rows.
#![allow(unused_imports)]
pub(crate) use crate::compiled::lane_words::memory_register;
use super::*;

/// Whether the iteration step at `pc` (`iteration_step_in_lane`) is a destructuring step as
/// `binding_iterator_step` emits it once its test is threaded: a plain read of the result's
/// `done`, a move of it to another register, a `JumpTrue` of it past the step, and a plain
/// read of the result's `value`.
pub(super) fn binding_step_in_lane(decoded: &[WideInstruction], pc: usize) -> bool {
    let result = decoded[pc].result_register();
    let record = |offset: usize| decoded.get(pc + offset).copied();
    let (Some(done_read), Some(flag), Some(test), Some(value)) = (
        record(BINDING_DONE_READ),
        record(BINDING_DONE_MOVE),
        record(BINDING_DONE_TEST),
        record(BINDING_VALUE_READ),
    ) else {
        return false;
    };
    let done = done_read.result_register();
    reads_result(done_read, result)
        && reads_result(value, result)
        && moves_done_flag(flag, done, result)
        && tests_done_flag(test, done, pc)
        && value.result_register() != done
        && value.result_register() != Register::from_raw(flag.a())
        && pc + BINDING_VALUE_READ + 1 < decoded.len()
}

/// Whether `read` is a plain read of the named field of the result register `result` (`reads_named_field`),
/// stored to another register.
fn reads_result(read: WideInstruction, result: Register) -> bool {
    quench_runtime::staged::reads_named_field(read.op())
        && read.result_flags() == 0
        && read.b() == result.raw()
}

/// Whether `flag` moves the `done` register to a register that is neither `done` nor `result`.
fn moves_done_flag(flag: WideInstruction, done: Register, result: Register) -> bool {
    flag.op().copies_register()
        && flag.result_flags() == 0
        && flag.b() == done.raw()
        && flag.a() != done.raw()
        && flag.a() != result.raw()
}

/// Whether `test` jumps when the `done` register is true, past the step's value read (`BINDING_VALUE_READ`).
fn tests_done_flag(test: WideInstruction, done: Register, pc: usize) -> bool {
    quench_runtime::staged::truth_jump(test.op()) == Some(true)
        && test.a() == done.raw()
        && test.jump_target() as usize > pc + BINDING_VALUE_READ
}

/// The row of a `Binary` or `NumericAdd` record whose only result flag is a numeric local target
/// (`FLAG_LOCAL_RESULT`), at accumulator field `acc`; `None` for any other record.
pub(super) fn local_result_row(instruction: WideInstruction, acc: u8) -> Option<LaneRow> {
    if instruction.result_flags() != quench_runtime::bytecode::NUMERIC_LOCAL_TARGET
        || !instruction.writes_numeric_local()
    {
        return None;
    }
    macro_rules! at {
        ($op:expr) => {
            match acc {
                ACC_NONE => lane_row!(generated_row; $op, ACC_NONE, lane_frame::FLAG_LOCAL_RESULT, false),
                ACC_B => lane_row!(generated_row; $op, ACC_B, lane_frame::FLAG_LOCAL_RESULT, false),
                _ => lane_row!(generated_row; $op, ACC_C, lane_frame::FLAG_LOCAL_RESULT, false),
            }
        };
    }
    match instruction.op() as u16 {
        quench_runtime::bytecode::index::BINARY => Some(at!(quench_runtime::bytecode::index::BINARY)),
        quench_runtime::bytecode::index::NUMERIC_ADD => {
            Some(at!(quench_runtime::bytecode::index::NUMERIC_ADD))
        }
        _ => None,
    }
}


/// A nested `GetField` whose only result flag stores its value to a field of `this` too
/// (`row_get_field_sink`).
pub(super) fn sinks_field_in_lane(instruction: WideInstruction) -> bool {
    instruction.result_flags() == quench_runtime::bytecode::SET_THIS_REGISTER
        && instruction.writes_current_this()
}

/// Whether the instruction's only result flag, if any, returns the result from the frame.
pub(super) fn returns_in_lane(instruction: WideInstruction) -> bool {
    instruction.result_flags() & !quench_runtime::bytecode::RETURN_REGISTER == 0
}

/// Whether a lane run of `instruction` could write `register`.
pub(super) fn writes_in_lane(instruction: WideInstruction, register: Register) -> bool {
    instruction
        .written_registers()
        .any(|written| written == register)
}

/// The row of a returning record of `kind` (`returning_kind`) in a view that has no leaf form:
/// each kind is one opcode's (its traits name it), so the record is that opcode's `returning_row`.
pub(super) fn returning_handler(kind: u8) -> LaneRow {
    match kind {
        RETURNING_FIELD => lane_row!(row_returning_field_first::<NOT_LEAF>; NOT_LEAF),
        RETURNING_UNARY => returning_row_of!(
            quench_runtime::bytecode::index::UNARY,
            RETURNING_UNARY,
            NOT_LEAF
        ),
        RETURNING_BINARY => returning_row_of!(
            quench_runtime::bytecode::index::BINARY,
            RETURNING_BINARY,
            NOT_LEAF
        ),
        RETURNING_OBJECT => returning_row_of!(
            quench_runtime::bytecode::OBJECT_PAIR,
            RETURNING_OBJECT,
            NOT_LEAF
        ),
        RETURNING_OBJECT_LITERAL => returning_row_of!(
            quench_runtime::bytecode::OBJECT_LITERAL_ROW,
            RETURNING_OBJECT_LITERAL,
            NOT_LEAF
        ),
        _ => returning_row_of!(
            quench_runtime::bytecode::SUPER_CONST_ARRAY_OBJECT,
            RETURNING_LITERAL,
            NOT_LEAF
        ),
    }
}

/// Whether local `slot` of `function` is a plain frame local: no environment holds it, no mapped
/// `arguments` aliases it and it is no self binding. A checked local row reads and writes such a slot
/// in its frame's locals (`lane_frame::row_frame`); any other slot takes its hand handler.
pub(super) fn plain_frame_local(function: &Function, slot: usize) -> bool {
    !function.local_slot_uses_environment(slot)
        && quench_runtime::vm::arguments::mapped_arguments_slot(function, slot).is_none()
        && !function.is_self_binding_slot(slot)
}
