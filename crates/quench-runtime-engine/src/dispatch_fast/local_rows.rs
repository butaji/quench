//! dispatch_fast: local rows.
#![allow(unused_imports)]
use super::*;

/// Whether the iteration step at `pc` (`iteration_step_in_lane`) is a destructuring step as
/// `binding_iterator_step` emits it once its test is threaded: a plain read of the result's
/// `done`, a move of it to another register, a `JumpTrue` of it past the step, and a plain
/// read of the result's `value`. `iterator_step_binding_miss` then makes the reads and the
/// move from the step itself; their atoms it tests as it runs.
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
        && value.result_register() != flag.a()
        && pc + BINDING_VALUE_READ + 1 < decoded.len()
}

/// Whether `read` is a plain read of the named field of the result register `result` (`reads_named_field`),
/// stored to another register.
fn reads_result(read: WideInstruction, result: u16) -> bool {
    quench_runtime::staged::reads_named_field(read.op())
        && read.result_flags() == 0
        && read.b() == result
}

/// Whether `flag` moves the `done` register to a register that is neither `done` nor `result`.
fn moves_done_flag(flag: WideInstruction, done: u16, result: u16) -> bool {
    quench_runtime::staged::copies_register(flag.op())
        && flag.result_flags() == 0
        && flag.b() == done
        && flag.a() != done
        && flag.a() != result
}

/// Whether `test` jumps when the `done` register is true, past the step's value read (`BINDING_VALUE_READ`).
fn tests_done_flag(test: WideInstruction, done: u16, pc: usize) -> bool {
    quench_runtime::staged::truth_jump(test.op()) == Some(true)
        && test.a() == done
        && test.jump_target() as usize > pc + BINDING_VALUE_READ
}

/// The row of a `Binary` or `NumericAdd` record whose only result flag is a numeric local target
/// (`FLAG_LOCAL_RESULT`), at accumulator field `acc`; `None` for any other record.
pub(super) fn local_result_row(instruction: WideInstruction, acc: u8) -> Option<Handler> {
    if instruction.result_flags() != quench_runtime::bytecode::NUMERIC_LOCAL_TARGET
        || !instruction.writes_numeric_local()
    {
        return None;
    }
    macro_rules! at {
        ($op:expr) => {
            match acc {
                ACC_NONE => generated_row!($op, ACC_NONE, lane_frame::FLAG_LOCAL_RESULT) as Handler,
                ACC_B => generated_row!($op, ACC_B, lane_frame::FLAG_LOCAL_RESULT) as Handler,
                _ => generated_row!($op, ACC_C, lane_frame::FLAG_LOCAL_RESULT) as Handler,
            }
        };
    }
    match instruction.op() as u16 {
        quench_runtime::staged::BINARY_ROW => Some(at!(quench_runtime::staged::BINARY_ROW)),
        quench_runtime::staged::NUMERIC_ADD_ROW => {
            Some(at!(quench_runtime::staged::NUMERIC_ADD_ROW))
        }
        _ => None,
    }
}

/// Whether `handler` is a numeric local target's row (`local_result_row`).
pub(super) fn is_local_result_row(handler: *const ()) -> bool {
    [
        quench_runtime::staged::BINARY_ROW,
        quench_runtime::staged::NUMERIC_ADD_ROW,
    ]
    .into_iter()
    .any(|op| {
        let instruction = WideInstruction::new(
            quench_runtime::bytecode::Op::from_index(usize::from(op)).unwrap(),
            quench_runtime::bytecode::NUMERIC_LOCAL_TARGET,
            0,
            0,
            0,
        );
        [ACC_NONE, ACC_B, ACC_C].into_iter().any(|acc| {
            local_result_row(instruction, acc).is_some_and(|row| row as *const () == handler)
        })
    })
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

/// The register every compiled linear-memory access of `function` goes
/// through, when there is exactly one: the direct accesses', or in a body with none, its
/// vector accesses' (`WasmMemoryAddress`) when the prologue binds it, as lowering binds a
/// memory32 memory once per call.
pub(crate) fn memory_register(function: &Function) -> Option<u16> {
    let instructions = || function.code.iter().map(|packed| function.widened(*packed));
    let direct =
        instructions().filter_map(quench_runtime::staged::wasm_memory::bound_memory_register);
    single_register(direct).or_else(|| {
        let vector = single_register(
            instructions()
                .filter(|instruction| quench_runtime::staged::wasm_memory_address(instruction.op()))
                .map(|instruction| instruction.c()),
        )?;
        instructions()
            .take_while(|instruction| quench_runtime::staged::wasm_setup_family(instruction.op()))
            .any(|instruction| {
                quench_runtime::staged::wasm_instance_binding(instruction.op())
                    && instruction.a() == vector
            })
            .then_some(vector)
    })
}

/// The one register `registers` names, when they name exactly one.
pub(super) fn single_register(mut registers: impl Iterator<Item = u16>) -> Option<u16> {
    let first = registers.next()?;
    registers.all(|register| register == first).then_some(first)
}

/// Whether a lane run of `instruction` could write `register`.
pub(super) fn writes_in_lane(instruction: WideInstruction, register: u16) -> bool {
    let op = instruction.op();
    let result = matches!(
        op.field_layout(InstructionField::A),
        FieldLayout::ResultRegister | FieldLayout::WriteRegister | FieldLayout::ReadWriteRegister
    ) && instruction.a() == register;
    let optional = op.field_layout(InstructionField::B) == FieldLayout::OptionalRegister
        && instruction
            .b()
            .checked_sub(quench_runtime::bytecode::OPTIONAL_REGISTER_BIAS)
            == Some(register);
    let filled = quench_runtime::staged::wasm_fill_registers(op)
        && (instruction.b()..instruction.b().saturating_add(instruction.c())).contains(&register);
    result || optional || filled
}

/// The handler of a returning record of `kind` (`returning_kind`) in a view that has no leaf form:
/// each kind is one opcode's (its traits name it), so the record is that opcode's `returning_row`.
pub(super) fn returning_handler(kind: u8) -> Handler {
    match kind {
        RETURNING_FIELD => row_returning_field_first::<NOT_LEAF>,
        RETURNING_UNARY => returning_row_of!(
            quench_runtime::bytecode::UNARY_ROW,
            RETURNING_UNARY,
            NOT_LEAF
        ) as Handler,
        RETURNING_BINARY => returning_row_of!(
            quench_runtime::bytecode::BINARY_ROW,
            RETURNING_BINARY,
            NOT_LEAF
        ) as Handler,
        RETURNING_OBJECT => returning_row_of!(
            quench_runtime::bytecode::OBJECT_PAIR,
            RETURNING_OBJECT,
            NOT_LEAF
        ) as Handler,
        RETURNING_OBJECT_LITERAL => returning_row_of!(
            quench_runtime::bytecode::OBJECT_LITERAL_ROW,
            RETURNING_OBJECT_LITERAL,
            NOT_LEAF
        ) as Handler,
        _ => returning_row_of!(
            quench_runtime::bytecode::SUPER_CONST_ARRAY_OBJECT,
            RETURNING_LITERAL,
            NOT_LEAF
        ) as Handler,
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
