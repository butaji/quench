//! dispatch_fast: operator specialization.
use super::*;

#[path = "operator_specialization/proved_arrays.rs"]
mod proved_arrays;
pub(super) use proved_arrays::{proof_span, specialize_proved_arrays};

/// Gives each `Binary` record that a `Return` consumes its returning form
/// (`specialize_returning_operator`, the calls thread's). Every other record keeps the handler
/// its generated row or jump row gave it: operand kinds and operators are the rows' own decode
/// (`Binary`, `JumpBinaryFalse`, `Unary`), not handler choices made here.
pub(super) fn specialize_returning_binaries(
    decoded: &[WideInstruction],
    constants: &[Value],
    records: &mut [RecordDraft],
) {
    let returning_binary = lane_row!(
        returning_row;
        quench_runtime::bytecode::BINARY_ROW as u16,
        NOT_LEAF,
        protocol_family::RETURN | (returning_code(RETURNING_BINARY, NOT_LEAF) as u16)
    )
    .kind();
    for (pc, &instruction) in decoded.iter().enumerate() {
        if records[pc].kind() == returning_binary {
            specialize_returning_operator(instruction, constants, &mut records[pc]);
        }
    }
}

/// Whether `instruction` is a plain `Binary` of an arithmetic operator (`arithmetic_operators!`).
fn arithmetic_binary_operator(instruction: WideInstruction) -> bool {
    macro_rules! pick {
        ($op:expr) => {
            ()
        };
    }
    quench_runtime::staged::meaning_facts::is_binary_instruction(instruction)
        && instruction.result_flags() == 0
        && instruction.numeric_local_target().is_none()
        && arithmetic_operators!(instruction.binary_operator(), pick).is_some()
}

/// Returns the fixed unary row handler when `instruction` is a plain `Unary` with a dedicated
/// operator row (`+x`, `-x`, string coercion).
fn fixed_unary_handler(instruction: WideInstruction) -> Option<LaneRow> {
    use oxc_ast::ast::UnaryOperator::{UnaryNegation, UnaryPlus};
    use quench_runtime::bytecode::{
        UNARY_ADD_OPERAND_STRING, UNARY_OP_EXACT_NEG, UNARY_OP_INT64_NOT, UNARY_OP_SEQUENCE_LENGTH,
        UNARY_TO_STRING_PRIMITIVE,
    };
    const OP: u16 = quench_runtime::staged::UNARY_ROW;
    const NEGATION: u32 = UnaryNegation as u32;
    const PLUS: u32 = UnaryPlus as u32;
    // The row of one fixed operator: its operator is both the row's parameter and its field.
    macro_rules! fixed {
        ($operator:expr) => {
            lane_row!(lane_frame::fixed_unary_row::<OP, { $operator as u8 }>; OP, $operator as u8)
        };
    }
    if instruction.result_flags() != 0 || instruction.numeric_local_target().is_some() {
        return None;
    }
    Some(match instruction.unary_operator() {
        NEGATION => fixed!(NEGATION),
        UNARY_OP_EXACT_NEG => fixed!(UNARY_OP_EXACT_NEG),
        UNARY_OP_INT64_NOT => fixed!(UNARY_OP_INT64_NOT),
        UNARY_OP_SEQUENCE_LENGTH => fixed!(UNARY_OP_SEQUENCE_LENGTH),
        PLUS => fixed!(PLUS),
        UNARY_TO_STRING_PRIMITIVE => fixed!(UNARY_TO_STRING_PRIMITIVE),
        UNARY_ADD_OPERAND_STRING => fixed!(UNARY_ADD_OPERAND_STRING),
        _ => return None,
    })
}

/// Whether `plain_operator_row` rewrites a plain `(handler, instruction)` record to a
/// dedicated operator/equality/unary row after fusion, so fusion and raw-double propagation leave it separate.
pub(crate) fn uses_plain_operator_row(kind: RowKind, instruction: WideInstruction) -> bool {
    if plain_row_accumulator::<{ quench_runtime::staged::BINARY_ROW }>(kind) == Some(0) {
        return instruction.result_flags() == 0
            && instruction.numeric_local_target().is_none()
            && (arithmetic_binary_operator(instruction)
                || quench_runtime::vm::operations::equality_operator(
                    instruction.binary_operator(),
                )
                .is_some());
    }
    plain_row_accumulator::<{ quench_runtime::staged::UNARY_ROW }>(kind) == Some(0)
        && fixed_unary_handler(instruction).is_some()
}

/// Gives each plain `Binary` or `Unary` record that still runs its generated row its operator row
/// (`operator_row`, `equality_row`, `fixed_unary_row`) in a single pass past fusion and hazard fallback.
pub(super) fn specialize_plain_operators(
    decoded: &[WideInstruction],
    constants: &[Value],
    records: &mut [RecordDraft],
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
    for (pc, &instruction) in decoded.iter().enumerate() {
        specialize_operator_record(
            pc,
            instruction,
            &mut records[pc],
            constants,
            kinds,
            speculating,
        );
        quicken_fixed_unary(instruction, &mut records[pc]);
    }
}

/// Gives a plain `Unary` record of a Number operator (`+`, `-`) or a string part's operator that still runs
/// its generated row with no accumulator field its operator's `fixed_unary_row`, which neither decodes nor
/// dispatches on it.
fn quicken_fixed_unary(instruction: WideInstruction, record: &mut RecordDraft) {
    const OP: u16 = quench_runtime::staged::UNARY_ROW;
    if plain_row_accumulator::<OP>(record.kind()) != Some(0) {
        return;
    }
    if let Some(row) = fixed_unary_handler(instruction) {
        record.set_row(row);
    }
}

/// The generic operator row of record `record`, the record at `pc` running `instruction`, where the
/// record runs a plain form of its operator (`specialize_plain_operators`).
fn specialize_operator_record(
    pc: usize,
    instruction: WideInstruction,
    record: &mut RecordDraft,
    constants: &[Value],
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
    let Some(acc) = plain_row_accumulator::<{ quench_runtime::staged::BINARY_ROW }>(record.kind())
    else {
        return;
    };
    if instruction.result_flags() != 0 || instruction.numeric_local_target().is_some() {
        return;
    }
    let operator = instruction.binary_operator();
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let is_arith = lane_frame::binary_number_kind(operator)
        == quench_runtime::staged::numeric::kind::ARITHMETIC;
    let form = operand_form(constants, left, right, is_arith);
    fold_constant_operand(constants, form, left, right, record);
    if let Some(row) = arithmetic_row(acc, form, operator) {
        record.set_row(row);
        specialize_proven_operator(pc, instruction, record, (form, acc), kinds, speculating);
    } else if let Some(row) = equality_row_of(acc, operator) {
        record.set_row(row);
    }
}

/// The staged Equality row of an equality `operator` (`==`, `!=`, `===`, `!==`) for the record's
/// accumulator `acc`, which decides any operand pair its words hold, not only a Number pair.
fn equality_row_of(acc: usize, operator: u32) -> Option<LaneRow> {
    quench_runtime::vm::operations::equality_operator(operator)?;
    const OP: u16 = quench_runtime::bytecode::BINARY_ROW as u16;
    Some(match acc {
        0 => lane_row!(lane_frame::equality_row::<OP, ACC_NONE>; OP, ACC_NONE),
        1 => lane_row!(lane_frame::equality_row::<OP, ACC_B>; OP, ACC_B),
        _ => lane_row!(lane_frame::equality_row::<OP, ACC_C>; OP, ACC_C),
    })
}

/// The accumulator index (`0` none, `1` B, `2` C) of a plain record of row `ROW` still running its
/// generated row, or `None` once another row has taken the record.
fn plain_row_accumulator<const ROW: u16>(kind: RowKind) -> Option<usize> {
    let plain = [
        lane_row!(generated_row; ROW, ACC_NONE, FLAG_UNREAD),
        lane_row!(generated_row; ROW, ACC_B, FLAG_UNREAD),
        lane_row!(generated_row; ROW, ACC_C, FLAG_UNREAD),
    ];
    plain.iter().position(|row| row.kind() == kind)
}

/// The constant value an operand names, or `None` for any non-constant operand.
fn constant_operand_value(
    constants: &[Value],
    operand: quench_runtime::bytecode::Operand,
) -> Option<Value> {
    (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
        .then(|| constants.get(usize::from(operand.payload())).copied())
        .flatten()
}

/// Folds the int32 or float64 constant that `form` expects into `record.mode`.
fn fold_constant_operand(
    constants: &[Value],
    form: u8,
    left: quench_runtime::bytecode::Operand,
    right: quench_runtime::bytecode::Operand,
    record: &mut RecordDraft,
) {
    use lane_frame::{OPERANDS_FLOAT64_CONST_LEFT, OPERANDS_REGISTER_FLOAT64, OPERANDS_REGISTER_INT32};
    match form {
        OPERANDS_REGISTER_INT32 => {
            if let Some(int) = constant_operand_value(constants, right).and_then(Value::as_int) {
                record.mode = u64::from(int as u32);
            }
        }
        OPERANDS_FLOAT64_CONST_LEFT => {
            if let Some(value) = constant_operand_value(constants, left) {
                record.mode = value.to_bits();
            }
        }
        OPERANDS_REGISTER_FLOAT64 => {
            if let Some(value) = constant_operand_value(constants, right) {
                record.mode = value.to_bits();
            }
        }
        _ => {}
    }
}

/// The operand form of a binary operator's `left` and `right` operands.
fn operand_form(
    constants: &[Value],
    left: quench_runtime::bytecode::Operand,
    right: quench_runtime::bytecode::Operand,
    is_arith: bool,
) -> u8 {
    use lane_frame::{
        OPERANDS_ANY, OPERANDS_FLOAT64_CONST_LEFT, OPERANDS_INT32, OPERANDS_REGISTER_CONSTANT,
        OPERANDS_REGISTER_FLOAT64, OPERANDS_REGISTER_INT32, OPERANDS_REGISTERS,
    };
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let is_int32 = |op| constant_operand_value(constants, op).is_some_and(|v| v.as_int().is_some());
    let is_double =
        |op| constant_operand_value(constants, op).is_some_and(Value::is_double);
    match (left.kind(), right.kind()) {
        (Some(Register), Some(Register)) => OPERANDS_REGISTERS,
        (Some(Register), Some(Constant)) if is_int32(right) => OPERANDS_REGISTER_INT32,
        (Some(Register), Some(Constant)) if is_arith && is_double(right) => {
            OPERANDS_REGISTER_FLOAT64
        }
        (Some(Register), Some(Constant)) => OPERANDS_REGISTER_CONSTANT,
        (Some(Constant), Some(Register)) if is_arith && is_double(left) => {
            OPERANDS_FLOAT64_CONST_LEFT
        }
        _ if is_int32(left) || is_int32(right) => OPERANDS_INT32,
        _ => OPERANDS_ANY,
    }
}

/// The arithmetic operator row of `operator` for the record's accumulator `acc` and operand `form`
/// (`specialize_operator_record`).
fn arithmetic_row(acc: usize, form: u8, operator: u32) -> Option<LaneRow> {
    macro_rules! pick {
        ($op:expr) => {
            if acc == 1 {
                operator_form_row::<ACC_B, { $op as u8 }>(form)
            } else {
                operator_form_row::<ACC_NONE, { $op as u8 }>(form)
            }
        };
    }
    arithmetic_operators!(operator, pick)
}

/// The row of arithmetic operator `OPERATOR` at accumulator `ACC` for the operand form `form`
/// (`OPERANDS_*`): the form is a runtime choice among the instances of one operator row.
fn operator_form_row<const ACC: u8, const OPERATOR: u8>(form: u8) -> LaneRow {
    use lane_frame::{
        OPERANDS_ANY, OPERANDS_FLOAT64_CONST_LEFT, OPERANDS_INT32, OPERANDS_REGISTER_CONSTANT,
        OPERANDS_REGISTER_FLOAT64, OPERANDS_REGISTER_INT32, OPERANDS_REGISTERS,
    };
    match form {
        OPERANDS_REGISTER_INT32 => binary_instance::<ACC, OPERATOR, OPERANDS_REGISTER_INT32>(),
        OPERANDS_FLOAT64_CONST_LEFT => {
            binary_instance::<ACC, OPERATOR, OPERANDS_FLOAT64_CONST_LEFT>()
        }
        OPERANDS_REGISTER_FLOAT64 => binary_instance::<ACC, OPERATOR, OPERANDS_REGISTER_FLOAT64>(),
        OPERANDS_REGISTERS => binary_full_instance::<ACC, OPERATOR, OPERANDS_REGISTERS>(),
        OPERANDS_REGISTER_CONSTANT => {
            binary_full_instance::<ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT>()
        }
        OPERANDS_INT32 => binary_full_instance::<ACC, OPERATOR, OPERANDS_INT32>(),
        _ => binary_full_instance::<ACC, OPERATOR, OPERANDS_ANY>(),
    }
}

/// The steady zero-frame instance of the `BINARY_ROW` operator row (`operator_row`).
const fn binary_instance<const ACC: u8, const OPERATOR: u8, const FORM: u8>() -> LaneRow {
    lane_row!(
        operator_row::<{ quench_runtime::bytecode::BINARY_ROW as u16 }, ACC, OPERATOR, FORM>;
        quench_runtime::bytecode::BINARY_ROW as u16,
        ACC,
        OPERATOR,
        FORM
    )
}

/// The full instance of the `BINARY_ROW` operator row (`operator_row_full`).
const fn binary_full_instance<const ACC: u8, const OPERATOR: u8, const FORM: u8>() -> LaneRow {
    lane_row!(
        lane_frame::operator_row_full::<{ quench_runtime::bytecode::BINARY_ROW as u16 }, ACC, OPERATOR, FORM>;
        quench_runtime::bytecode::BINARY_ROW as u16,
        ACC,
        OPERATOR,
        FORM
    )
}

/// The proven form of the generic operator record `record` at `pc` (`specialize_plain_operators`), or
/// its guarded form where the kinds prove neither register of a register pair.
fn specialize_proven_operator(
    pc: usize,
    instruction: WideInstruction,
    record: &mut RecordDraft,
    (form, acc): (u8, usize),
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
    let generic = record.row();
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
        speculating.push((pc as u32, proven_handler, generic));
    }
    record.set_row(proven_handler);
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
        OPERANDS_REGISTERS if acc != 1 && proven(left) && proven(right) => Some(OPERANDS_PROVEN),
        OPERANDS_REGISTER_INT32 if acc != 1 && proven(left) => Some(OPERANDS_PROVEN_INT32),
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
fn proven_operator_row(proven_form: u8, operator: u32) -> Option<LaneRow> {
    macro_rules! proven_at {
        ($op:expr) => {
            proven_form_row::<{ $op as u8 }>(proven_form)
        };
    }
    arithmetic_operators!(operator, proven_at)
}

/// The instance of the proven operator row of `OPERATOR` at `proven_form` (`OPERANDS_PROVEN` or
/// `OPERANDS_PROVEN_INT32`).
fn proven_form_row<const OPERATOR: u8>(proven_form: u8) -> LaneRow {
    use lane_frame::{OPERANDS_PROVEN, OPERANDS_PROVEN_INT32};
    if proven_form == OPERANDS_PROVEN {
        binary_instance::<ACC_NONE, OPERATOR, OPERANDS_PROVEN>()
    } else {
        binary_instance::<ACC_NONE, OPERATOR, OPERANDS_PROVEN_INT32>()
    }
}

fn guarded_row_for<const ACC: u8>(operator: u32) -> Option<LaneRow> {
    macro_rules! guarded_at {
        ($op:expr) => {
            binary_instance::<ACC, { $op as u8 }, { lane_frame::OPERANDS_GUARDED }>()
        };
    }
    arithmetic_operators!(operator, guarded_at)
}

/// The guarded form of a register pair's operator record (`OPERANDS_GUARDED`): tests int32 tags in
/// place and transitions float64 pairs to `OPERANDS_FLOAT64` or mixed pairs to `OPERANDS_REGISTERS`.
fn specialize_guarded_operator(
    instruction: WideInstruction,
    record: &mut RecordDraft,
    form: u8,
    acc: usize,
) {
    if form != lane_frame::OPERANDS_REGISTERS {
        return;
    }
    let row = if acc == 1 {
        guarded_row_for::<ACC_B>(instruction.binary_operator())
    } else {
        guarded_row_for::<ACC_NONE>(instruction.binary_operator())
    };
    if let Some(guarded_row) = row {
        record.set_row(guarded_row);
    }
}

/// Runs each `LoadConst` whose register the next record, a `Return`, returns as one record
/// (`return_constant_miss`). The `Return` record stays for jumps that reach it, and the
/// fused record's general return continues there.
pub(super) fn specialize_constant_returns(records: &mut [RecordDraft]) {
    let load = lane_row!(
        generated_row;
        quench_runtime::staged::LOAD_CONST_ROW,
        ACC_NONE,
        FLAG_UNREAD
    )
    .kind();
    let ret = lane_row!(
        protocol_row;
        quench_runtime::bytecode::RETURN_ROW as u16,
        ACC_NONE,
        protocol_family::RETURN | (returning_code(RETURN_KIND, NOT_LEAF) as u16)
    )
    .kind();
    let constant_return = lane_row!(
        protocol_row;
        quench_runtime::bytecode::RETURN_ROW as u16,
        ACC_NONE,
        protocol_family::RETURN | (returning_code(CONSTANT_KIND, NOT_LEAF) as u16)
    );
    for pc in 0..records.len().saturating_sub(1) {
        if records[pc].kind() == load
            && records[pc + 1].kind() == ret
            && records[pc + 1].a == records[pc].a
            && records[pc + 1].b == quench_runtime::bytecode::RETURN_MODE_SINGLE
        {
            records[pc].set_row(constant_return);
        }
    }
}
