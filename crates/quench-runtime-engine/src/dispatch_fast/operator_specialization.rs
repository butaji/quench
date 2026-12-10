//! dispatch_fast: operator specialization.
#![allow(unused_imports)]
use super::*;

#[path = "operator_specialization/proved_arrays.rs"]
mod proved_arrays;
pub(super) use proved_arrays::{proof_span, proved_row, specialize_proved_arrays};

/// Gives each `Binary` record that a `Return` consumes its returning form
/// (`specialize_returning_operator`, the calls thread's). Every other record keeps the handler
/// its generated row or jump row gave it: operand kinds and operators are the rows' own decode
/// (`Binary`, `JumpBinaryFalse`, `Unary`), not handler choices made here.
pub(super) fn specialize_returning_binaries(
    decoded: &[WideInstruction],
    constants: &[Value],
    records: &mut [LaneInstruction],
) {
    let returning_binary = returning_row_of!(
        quench_runtime::bytecode::BINARY_ROW,
        RETURNING_BINARY,
        NOT_LEAF
    ) as *const ();
    for (pc, &instruction) in decoded.iter().enumerate() {
        if records[pc].handler == returning_binary {
            specialize_returning_operator(instruction, constants, &mut records[pc]);
        }
    }
}

/// Whether `instruction` is a plain `Binary` of an arithmetic operator (`arithmetic_operators!`), which
/// `specialize_plain_operators` gives its operator's row.
pub(super) fn arithmetic_binary(instruction: WideInstruction) -> bool {
    macro_rules! pick {
        ($op:expr) => {
            ()
        };
    }
    quench_runtime::staged::meaning_facts::is_binary_instruction(instruction)
        && instruction.result_flags() == 0
        && arithmetic_operators!(instruction.binary_operator(), pick).is_some()
}

/// Gives each plain `Binary` record of an arithmetic operator that still runs its generated row, at
/// any accumulator field, that operator's `operator_row`: the operator becomes a parameter of the
/// instantiation, so the row neither decodes nor dispatches on it (179 against 64 instructions for an
/// int32 add). Its operand kinds and any int32 constant operand pick the form (`OPERANDS_*`). Its misses go back to the
/// generated row, so every operand pair stays decided by the one staged row.
///
/// Where the registers' int32 kinds (`kinds`) prove every register operand of a record with no
/// accumulator field an int32, it takes the proven form (`OPERANDS_PROVEN`, `OPERANDS_PROVEN_INT32`),
/// which reads them with no tag test; one that reads a speculative register is listed in
/// `speculating` with its checked form (`LaneView::retire_int_speculation`). Where the kinds prove no such
/// operand, a register pair takes the guarded form (`OPERANDS_GUARDED`): it tests the tags and runs the proven one.
pub(super) fn specialize_plain_operators(
    decoded: &[WideInstruction],
    constants: &[Value],
    records: &mut [LaneInstruction],
    accumulator_free: bool,
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    for (pc, &instruction) in decoded.iter().enumerate() {
        specialize_operator_record(
            pc,
            instruction,
            &mut records[pc],
            constants,
            accumulator_free,
            kinds,
            speculating,
        );
        quicken_fixed_unary(instruction, &mut records[pc]);
    }
}

/// Gives a plain `Unary` record of a Number operator (`+`, `-`) or a string part's operator that still runs
/// its generated row with no accumulator field its operator's `fixed_unary_row`, which neither decodes nor
/// dispatches on it.
fn quicken_fixed_unary(instruction: WideInstruction, record: &mut LaneInstruction) {
    const OP: u16 = quench_runtime::staged::UNARY_ROW;
    if plain_row_accumulator::<OP>(record.handler) != Some(0)
        || instruction.result_flags() != 0
        || instruction.numeric_local_target().is_some()
    {
        return;
    }
    if let Some(handler) = fixed_unary_handler(instruction.unary_operator()) {
        record.handler = handler as *const ();
    }
}

fn fixed_unary_handler(operator: u32) -> Option<Handler> {
    use oxc_ast::ast::UnaryOperator::{UnaryNegation, UnaryPlus};
    use quench_runtime::bytecode::{
        UNARY_ADD_OPERAND_STRING, UNARY_OP_EXACT_NEG, UNARY_OP_INT64_NOT,
        UNARY_OP_SEQUENCE_LENGTH, UNARY_TO_STRING_PRIMITIVE,
    };
    const OP: u16 = quench_runtime::staged::UNARY_ROW;
    const NEGATION: u32 = UnaryNegation as u32;
    const PLUS: u32 = UnaryPlus as u32;
    Some(match operator {
        NEGATION => lane_frame::fixed_unary_row::<OP, { NEGATION as u8 }>,
        PLUS => lane_frame::fixed_unary_row::<OP, { PLUS as u8 }>,
        UNARY_TO_STRING_PRIMITIVE => {
            lane_frame::fixed_unary_row::<OP, { UNARY_TO_STRING_PRIMITIVE as u8 }>
        }
        UNARY_ADD_OPERAND_STRING => {
            lane_frame::fixed_unary_row::<OP, { UNARY_ADD_OPERAND_STRING as u8 }>
        }
        UNARY_OP_EXACT_NEG => lane_frame::fixed_unary_row::<OP, { UNARY_OP_EXACT_NEG as u8 }>,
        UNARY_OP_INT64_NOT => lane_frame::fixed_unary_row::<OP, { UNARY_OP_INT64_NOT as u8 }>,
        UNARY_OP_SEQUENCE_LENGTH => {
            lane_frame::fixed_unary_row::<OP, { UNARY_OP_SEQUENCE_LENGTH as u8 }>
        }
        _ => return None,
    })
}

/// The generic operator row of record `record`, the record at `pc` running `instruction`, where the
/// record runs a plain form of its operator (`specialize_plain_operators`).
fn specialize_operator_record(
    pc: usize,
    instruction: WideInstruction,
    record: &mut LaneInstruction,
    constants: &[Value],
    accumulator_free: bool,
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    use lane_frame::OPERANDS_REGISTER_INT32;
    let Some(acc) = plain_row_accumulator::<{ quench_runtime::staged::BINARY_ROW }>(record.handler) else {
        return;
    };
    if accumulator_free && acc != 0 {
        return;
    }
    if instruction.result_flags() != 0 || instruction.numeric_local_target().is_some() {
        return;
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let form = operand_form(constants, left, right);
    // The int32 form's constant, folded into the record (`operator_row` reads it from `mode`, which
    // no fused record has here: fusion runs after this pass and assigns `mode` with its handler).
    if form == OPERANDS_REGISTER_INT32 {
        fold_int32_constant(constants, right, record);
    }
    if let Some(handler) = arithmetic_row(acc, form, instruction.binary_operator()) {
        record.handler = handler as *const ();
        specialize_proven_operator(pc, instruction, record, (form, acc), kinds, speculating);
    } else if let Some(handler) = equality_row_of(acc, instruction.binary_operator()) {
        record.handler = handler as *const ();
    }
}

/// The staged Equality row of an equality `operator` (`==`, `!=`, `===`, `!==`) for the record's
/// accumulator `acc`, which decides any operand pair its words hold, not only a Number pair.
fn equality_row_of(acc: usize, operator: u32) -> Option<Handler> {
    quench_runtime::vm::operations::equality_operator(operator)?;
    const OP: u16 = quench_runtime::bytecode::BINARY_ROW as u16;
    Some(match acc {
        0 => lane_frame::equality_row::<OP, ACC_NONE> as Handler,
        1 => lane_frame::equality_row::<OP, ACC_B> as Handler,
        _ => lane_frame::equality_row::<OP, ACC_C> as Handler,
    })
}

/// The accumulator index (`0` none, `1` B, `2` C) of a plain record of row `ROW` still running its
/// generated row, or `None` once another row has taken the record.
fn plain_row_accumulator<const ROW: u16>(handler: *const ()) -> Option<usize> {
    macro_rules! row_at {
        ($acc:expr) => {
            generated_row!(ROW, $acc, FLAG_UNREAD) as Handler
                as *const ()
        };
    }
    let plain = [row_at!(ACC_NONE), row_at!(ACC_B), row_at!(ACC_C)];
    plain.iter().position(|row| *row == handler)
}

/// Folds the int32 constant that operand `right` names into `record.mode`, where the int32 form reads it.
fn fold_int32_constant(
    constants: &[Value],
    right: quench_runtime::bytecode::Operand,
    record: &mut LaneInstruction,
) {
    if let Some(constant) = constants
        .get(usize::from(right.payload()))
        .and_then(|constant| constant.as_int())
    {
        record.mode = u64::from(constant as u32);
    }
}

/// The operand form of a binary operator's `left` and `right` operands: the int32 forms name a
/// constant among the operands (`operand_form`'s register or constant arms).
fn operand_form(
    constants: &[Value],
    left: quench_runtime::bytecode::Operand,
    right: quench_runtime::bytecode::Operand,
) -> u8 {
    use lane_frame::{
        OPERANDS_ANY, OPERANDS_INT32, OPERANDS_REGISTER_CONSTANT, OPERANDS_REGISTER_INT32,
        OPERANDS_REGISTERS,
    };
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let int32_constant = |operand: quench_runtime::bytecode::Operand| {
        operand.kind() == Some(Constant)
            && constants
                .get(usize::from(operand.payload()))
                .is_some_and(|constant| constant.as_int().is_some())
    };
    match (left.kind(), right.kind()) {
        (Some(Register), Some(Register)) => OPERANDS_REGISTERS,
        (Some(Register), Some(Constant)) if int32_constant(right) => OPERANDS_REGISTER_INT32,
        (Some(Register), Some(Constant)) => OPERANDS_REGISTER_CONSTANT,
        _ if int32_constant(left) || int32_constant(right) => OPERANDS_INT32,
        _ => OPERANDS_ANY,
    }
}

/// The arithmetic operator row of `operator` for the record's accumulator `acc` and operand `form`
/// (`specialize_operator_record`).
fn arithmetic_row(acc: usize, form: u8, operator: u32) -> Option<Handler> {
    macro_rules! pick {
        ($op:expr) => {
            match acc {
                0 => operator_form_row::<ACC_NONE, { $op as u8 }>(form),
                1 => operator_form_row::<ACC_B, { $op as u8 }>(form),
                _ => operator_form_row::<ACC_C, { $op as u8 }>(form),
            }
        };
    }
    arithmetic_operators!(operator, pick)
}

/// The row of arithmetic operator `OPERATOR` at accumulator `ACC` for the operand form `form`
/// (`OPERANDS_*`): the form is a runtime choice among the instances of one operator row.
fn operator_form_row<const ACC: u8, const OPERATOR: u8>(form: u8) -> Handler {
    use lane_frame::{
        OPERANDS_ANY, OPERANDS_INT32, OPERANDS_REGISTER_CONSTANT, OPERANDS_REGISTER_INT32,
        OPERANDS_REGISTERS,
    };
    match form {
        OPERANDS_REGISTERS => binary_instance::<ACC, OPERATOR, OPERANDS_REGISTERS>(),
        OPERANDS_REGISTER_INT32 => binary_instance::<ACC, OPERATOR, OPERANDS_REGISTER_INT32>(),
        OPERANDS_REGISTER_CONSTANT => {
            binary_instance::<ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT>()
        }
        OPERANDS_INT32 => binary_instance::<ACC, OPERATOR, OPERANDS_INT32>(),
        _ => binary_instance::<ACC, OPERATOR, OPERANDS_ANY>(),
    }
}

/// The instance of the `BINARY_ROW` operator row for accumulator `ACC`, operator `OPERATOR` and
/// operand form `FORM` (`OPERANDS_*`).
const fn binary_instance<const ACC: u8, const OPERATOR: u8, const FORM: u8>() -> Handler {
    operator_row::<{ quench_runtime::bytecode::BINARY_ROW as u16 }, ACC, OPERATOR, FORM> as Handler
}

/// The proven form of the generic operator record `record` at `pc` (`specialize_plain_operators`), or
/// its guarded form where the kinds prove neither register of a register pair.
fn specialize_proven_operator(
    pc: usize,
    instruction: WideInstruction,
    record: &mut LaneInstruction,
    (form, acc): (u8, usize),
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    let generic = record.handler;
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let Some(proven_form) = proven_operand_form(pc, kinds, (form, acc), (left, right)) else {
        specialize_guarded_operator(instruction, record, form, acc);
        return;
    };
    let Some(proven_handler) = proven_operator_row(proven_form, instruction.binary_operator())
    else {
        return;
    };
    if speculative_register(kinds, pc, left) || speculative_register(kinds, pc, right) {
        speculating.push((pc as u32, proven_handler as *const (), generic));
    }
    record.handler = proven_handler as *const ();
}

/// The proven operand form of a record at `pc` (`OPERANDS_PROVEN`, `OPERANDS_PROVEN_INT32`): the kinds
/// prove each register operand an int32, and the record runs no accumulator field.
fn proven_operand_form(
    pc: usize,
    kinds: Option<&int_kinds::IntKinds>,
    (form, acc): (u8, usize),
    (left, right): (
        quench_runtime::bytecode::Operand,
        quench_runtime::bytecode::Operand,
    ),
) -> Option<u8> {
    use lane_frame::{
        OPERANDS_PROVEN, OPERANDS_PROVEN_INT32, OPERANDS_REGISTER_INT32, OPERANDS_REGISTERS,
    };
    let proven = |operand| proven_register(kinds, pc, operand);
    match form {
        OPERANDS_REGISTERS if acc == 0 && proven(left) && proven(right) => Some(OPERANDS_PROVEN),
        OPERANDS_REGISTER_INT32 if acc == 0 && proven(left) => Some(OPERANDS_PROVEN_INT32),
        _ => None,
    }
}

/// Whether `operand` is a register that the kinds prove an int32 at `pc`.
fn proven_register(
    kinds: Option<&int_kinds::IntKinds>,
    pc: usize,
    operand: quench_runtime::bytecode::Operand,
) -> bool {
    operand
        .register_index()
        .is_some_and(|register| kinds.is_some_and(|kinds| kinds.proven(pc, register)))
}

/// Whether `operand` is a register that the kinds mark speculative at `pc`.
fn speculative_register(
    kinds: Option<&int_kinds::IntKinds>,
    pc: usize,
    operand: quench_runtime::bytecode::Operand,
) -> bool {
    operand.register_index().is_some_and(|register| {
        kinds.is_some_and(|kinds| kinds.of(pc, register) == int_kinds::Kind::Speculative)
    })
}

/// The proven arithmetic row of `operator` at `proven_form` (`proven_operand_form`).
fn proven_operator_row(proven_form: u8, operator: u32) -> Option<Handler> {
    macro_rules! proven_at {
        ($op:expr) => {
            proven_form_row::<{ $op as u8 }>(proven_form)
        };
    }
    arithmetic_operators!(operator, proven_at)
}

/// The instance of the proven operator row of `OPERATOR` at `proven_form` (`OPERANDS_PROVEN` or
/// `OPERANDS_PROVEN_INT32`).
fn proven_form_row<const OPERATOR: u8>(proven_form: u8) -> Handler {
    use lane_frame::{OPERANDS_PROVEN, OPERANDS_PROVEN_INT32};
    if proven_form == OPERANDS_PROVEN {
        binary_instance::<ACC_NONE, OPERATOR, OPERANDS_PROVEN>()
    } else {
        binary_instance::<ACC_NONE, OPERATOR, OPERANDS_PROVEN_INT32>()
    }
}

/// The guarded form of a register pair's operator record (`OPERANDS_GUARDED`): the same operator's
/// instance that tests the tags once and runs the proven one. Not listed in `speculating`: its guard
/// is the check, and its general form is the record's requicken target. A register and an int32
/// constant keep their int32 form, which tests one tag already.
fn specialize_guarded_operator(
    instruction: WideInstruction,
    record: &mut LaneInstruction,
    form: u8,
    acc: usize,
) {
    use lane_frame::{OPERANDS_GUARDED, OPERANDS_REGISTERS};
    macro_rules! guarded_at {
        ($op:expr) => {
            operator_row::<
                { quench_runtime::bytecode::BINARY_ROW as u16 },
                ACC_NONE,
                { $op as u8 },
                OPERANDS_GUARDED,
            > as Handler
        };
    }
    if form == OPERANDS_REGISTERS
        && acc == 0
        && let Some(guarded_handler) =
            arithmetic_operators!(instruction.binary_operator(), guarded_at)
    {
        record.handler = guarded_handler as *const ();
    }
}

/// Runs each `LoadConst` whose register the next record, a `Return`, returns as one record
/// (`return_constant_miss`). The `Return` record stays for jumps that reach it, and the
/// fused record's general return continues there.
pub(super) fn specialize_constant_returns(records: &mut [LaneInstruction]) {
    let load = generated_row!(
        quench_runtime::staged::LOAD_CONST_ROW,
        ACC_NONE,
        FLAG_UNREAD
    ) as Handler as *const ();
    let ret = return_row!(
        quench_runtime::bytecode::RETURN_ROW,
        returning_code(RETURN_KIND, NOT_LEAF)
    ) as *const ();
    for pc in 0..records.len().saturating_sub(1) {
        if records[pc].handler == load
            && records[pc + 1].handler == ret
            && records[pc + 1].a == records[pc].a
        {
            records[pc].handler = return_row!(
                quench_runtime::bytecode::RETURN_ROW,
                returning_code(CONSTANT_KIND, NOT_LEAF)
            ) as *const ();
        }
    }
}
