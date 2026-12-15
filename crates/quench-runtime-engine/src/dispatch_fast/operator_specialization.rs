//! dispatch_fast: operator specialization.
use super::*;
use crate::dispatch_fast::rewrite;
use super::quickening::{NO_OPERATOR, OPERAND_KINDS, PROGRAM_TEXT, SiteEdge};
use quench_rows::Dep;
use quench_rows::guard::{Cons, IntKind, Nil};
use quench_rows::specialization::{Observation, Observed, SiteFact};
use super::int_steps::int_observation;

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
    let returning_binary =
        returning_row_of!(quench_runtime::bytecode::BINARY_ROW, RETURNING_BINARY, NOT_LEAF).kind();
    for (pc, &instruction) in decoded.iter().enumerate() {
        if records[pc].kind() == returning_binary {
            specialize_returning_operator(instruction, constants, &mut records[pc]);
        }
    }
}

macro_rules! one_operator {
    ($op:expr) => {
        $op
    };
}

/// The generated binary row proves which operand layout we can decode. Fusion and
/// quickening agree on which result forms can keep an operator in the lane.
fn plain_binary(kind: RowKind, instruction: WideInstruction) -> Option<(usize, u32)> {
    let acc = plain_row_accumulator::<{ quench_runtime::staged::BINARY_ROW }>(kind)?;
    (instruction.result_flags() == 0 && instruction.numeric_local_target().is_none())
        .then(|| (acc, instruction.binary_operator()))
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
    if let Some((acc, operator)) = plain_binary(kind, instruction) {
        return acc == 0
            && (arithmetic_operators!(operator, one_operator).is_some()
                || quench_runtime::vm::operations::equality_operator(operator).is_some());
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
    edge: SiteEdge<'_>,
) {
    for (pc, &instruction) in decoded.iter().enumerate() {
        specialize_operator_record(
            pc,
            edge,
            instruction,
            &mut records[pc],
            constants,
            kinds,
            speculating,
        );
        quicken_fixed_unary(edge, pc, instruction, &mut records[pc]);
    }
}

/// Gives a plain `Unary` record of a Number operator (`+`, `-`) or a string part's operator that still runs
/// its generated row with no accumulator field its operator's `fixed_unary_row`, which neither decodes nor
/// dispatches on it. The row is the one of its operator alone, so it is installed under that leaf.
fn quicken_fixed_unary(
    edge: SiteEdge<'_>,
    pc: usize,
    instruction: WideInstruction,
    record: &mut RecordDraft,
) {
    const OP: u16 = quench_runtime::staged::UNARY_ROW;
    if plain_row_accumulator::<OP>(record.kind()) != Some(0) {
        return;
    }
    let Some(row) = fixed_unary_handler(instruction) else {
        return;
    };
    let Ok(operator) = u8::try_from(instruction.unary_operator()) else {
        return;
    };
    if let Some(row) = edge.quicken_decoded(pc, row, (OP, ACC_NONE, operator)) {
        rewrite::draft::<rewrite::Quicken>(record, row, rewrite::UNCONDITIONAL);
    }
}

/// The generic operator row of record `record`, the record at `pc` running `instruction`, where the
/// record runs a plain form of its operator (`specialize_plain_operators`).
fn specialize_operator_record(
    pc: usize,
    edge: SiteEdge<'_>,
    instruction: WideInstruction,
    record: &mut RecordDraft,
    constants: &[Value],
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
    use lane_frame::OPERANDS_REGISTER_INT32;
    let Some((acc, operator)) = plain_binary(record.kind(), instruction) else {
        return;
    };
    let site = OperatorSite { pc, operator };
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let form = operand_form(constants, left, right);
    if form == OPERANDS_REGISTER_INT32 {
        fold_int32_constant(constants, right, record);
    }
    if let Some(projected) = arithmetic_row(site, edge, acc, form) {
        projected.draft_into(record);
        specialize_proven_operator(site, edge, instruction, record, (form, acc), kinds, speculating);
    } else {
        quicken_equality(edge, pc, acc, site.operator, record);
    }
}

/// Gives the record at `pc` of accumulator index `acc` the staged Equality row of its equality `operator`
/// (`equality_row_of`). That row decides any operator's pair, so one row serves every equality of the accumulator,
/// installed under the leaf of the row's accumulator alone.
fn quicken_equality(edge: SiteEdge<'_>, pc: usize, acc: usize, operator: u32, record: &mut RecordDraft) {
    const OP: u16 = quench_runtime::bytecode::BINARY_ROW as u16;
    let Some(row) = equality_row_of(acc, operator) else {
        return;
    };
    let leaf_acc = OPERATOR_ACCS[acc.min(OPERATOR_ACCS.len() - 1)];
    if let Some(row) = edge.quicken_decoded(pc, row, (OP, leaf_acc, NO_OPERATOR)) {
        rewrite::draft::<rewrite::Quicken>(record, row, rewrite::UNCONDITIONAL);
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

/// Folds the int32 constant that operand `right` names into `record.mode`, where the int32 form reads it.
fn fold_int32_constant(
    constants: &[Value],
    right: quench_runtime::bytecode::Operand,
    record: &mut RecordDraft,
) {
    if let Some(constant) = constants
        .get(usize::from(right.payload()))
        .and_then(|constant| constant.as_int())
    {
        record.mode = u64::from(constant as u32);
    }
}

/// The operand form of a binary operator's `left` and `right` operands: each operand's kind for its form
/// (`operand_kind`), matched to the form's shape (`plain_form_of`).
fn operand_form(
    constants: &[Value],
    left: quench_runtime::bytecode::Operand,
    right: quench_runtime::bytecode::Operand,
) -> u8 {
    lane_frame::plain_form_of(operand_kind(constants, left), operand_kind(constants, right))
}

/// The kind of `operand` for its operand form: an int32 constant is a constant that holds an int32.
fn operand_kind(
    constants: &[Value],
    operand: quench_runtime::bytecode::Operand,
) -> lane_frame::FormOperand {
    use lane_frame::FormOperand as Kind;
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    match operand.kind() {
        Some(Register) => Kind::Register,
        _ if is_int32_constant(constants, operand) => Kind::Int32Constant,
        Some(Constant) => Kind::Constant,
        _ => Kind::Any,
    }
}

/// Whether `operand` names a constant of `constants` that holds an int32.
fn is_int32_constant(constants: &[Value], operand: quench_runtime::bytecode::Operand) -> bool {
    operand
        .constant_index()
        .and_then(|index| constants.get(usize::from(index)))
        .is_some_and(|constant| constant.as_int().is_some())
}

/// An operator row quickened on the operand kinds its site observed, with the observation that proves them.
struct Projected {
    row: LaneRow,
    observation: Observation,
}

impl Projected {
    /// Gives `record` the row, as `QuickenOperands` justifies by the observation's proof of the kinds.
    fn draft_into(self, record: &mut RecordDraft) {
        if let Some(assumed) = self.observation.discharge() {
            rewrite::draft::<rewrite::QuickenOperands>(record, self.row, assumed);
        }
    }
}

/// The arithmetic operator row of `operator` for the record's accumulator `acc` and operand `form`
/// (`specialize_operator_record`): the projection of `guard(form, Binary at acc and operator)`.
fn arithmetic_row(site: OperatorSite, edge: SiteEdge<'_>, acc: usize, form: u8) -> Option<Projected> {
    let acc = acc.min(OPERATOR_ACCS.len() - 1);
    project_operator(site, edge, acc, form, PROGRAM_TEXT)
}

/// The accumulators an operator row takes, by the record's accumulator index.
const OPERATOR_ACCS: [u8; 3] = [ACC_NONE, ACC_B, ACC_C];

/// The instance of the `BINARY_ROW` operator row for accumulator `ACC`, operator `OPERATOR` and
/// operand form `FORM` (`OPERANDS_*`).
const fn binary_instance<const ACC: u8, const OPERATOR: u8, const FORM: u8>() -> LaneRow {
    lane_row!(
        operator_row::<{ quench_runtime::bytecode::BINARY_ROW as u16 }, ACC, OPERATOR, FORM>;
        quench_runtime::bytecode::BINARY_ROW as u16,
        ACC,
        OPERATOR,
        FORM
    )
}

/// Index by the facts the site already knows. Only plain forms can use an accumulator.
/// The selector narrows the candidates, while the projection still checks the row's image and proof.
const fn operator_forms<const OP: u8, const ACC: u8>() -> [LaneRow; lane_frame::FORM_COUNT] {
    use lane_frame::{
        FORM_COUNT, OPERANDS_ANY, OPERANDS_CONSTANT_REGISTER, OPERANDS_GUARDED, OPERANDS_INT32,
        OPERANDS_PROVEN, OPERANDS_PROVEN_INT32, OPERANDS_REGISTER_CONSTANT,
        OPERANDS_REGISTER_INT32, OPERANDS_REGISTERS,
    };
    let mut rows = [LaneRow::NONE; FORM_COUNT];
    macro_rules! install {
        ($($form:ident),+) => {
            $(rows[$form as usize] = binary_instance::<ACC, OP, $form>();)+
        };
    }
    install!(OPERANDS_ANY, OPERANDS_REGISTERS, OPERANDS_REGISTER_CONSTANT,
        OPERANDS_REGISTER_INT32, OPERANDS_INT32, OPERANDS_CONSTANT_REGISTER);
    if ACC == ACC_NONE {
        install!(OPERANDS_PROVEN, OPERANDS_PROVEN_INT32, OPERANDS_GUARDED);
    }
    rows
}

fn operator_candidate(operator: u32, index: usize, form: u8) -> Option<LaneRow> {
    macro_rules! rows {
        ($op:expr) => {
            const { &[
                operator_forms::<{ $op as u8 }, { OPERATOR_ACCS[0] }>(),
                operator_forms::<{ $op as u8 }, { OPERATOR_ACCS[1] }>(),
                operator_forms::<{ $op as u8 }, { OPERATOR_ACCS[2] }>(),
            ] }
        };
    }
    let forms = arithmetic_operators!(operator, rows)?;
    let base = form & !lane_frame::OPERANDS_NOTED;
    forms[index].get(usize::from(base)).copied()
}

/// The interpreter's projection of `guard(form, Binary at acc and operator)`: the quickened operator row
/// whose image is that combinator (`RowKind::guard`); `None` where no such row exists.
fn project_operator(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    acc: usize,
    form: u8,
    dependency: Dep,
) -> Option<Projected> {
    let class = quench_runtime::vm::engine_types::operand_class(form);
    let observation =
        edge.observe(site.pc, dependency, SiteFact::Operands(class), Observed::Operands(class))?;
    let op = quench_runtime::bytecode::BINARY_ROW as u16;
    let candidate = operator_candidate(site.operator, acc, form)?;
    let acc = OPERATOR_ACCS[acc];
    let row = edge.quicken(candidate, (op, acc, u8::try_from(site.operator).ok()?), &observation)?;
    Some(Projected { row, observation })
}

/// An operator record's site: its pc and its operator, observed at the edge its function is.
#[derive(Clone, Copy)]
struct OperatorSite {
    pc: usize,
    operator: u32,
}

/// The proven form of the generic operator record `record` at `pc` (`specialize_plain_operators`), or
/// its guarded form where the kinds prove neither register of a register pair.
fn specialize_proven_operator(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    instruction: WideInstruction,
    record: &mut RecordDraft,
    (form, acc): (u8, usize),
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, LaneRow, LaneRow)>,
) {
    let (pc, generic) = (site.pc, record.row());
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let Some(proven_form) = proven_operand_form(pc, kinds, (form, acc), (left, right)) else {
        specialize_guarded_operator(site, edge, record, form, acc);
        return;
    };
    let speculative = speculative_register(kinds, pc, left) || speculative_register(kinds, pc, right);
    let dependency = if speculative { OPERAND_KINDS } else { PROGRAM_TEXT };
    let Some(ints) = kinds.and_then(|kinds| int_observation(edge, pc, dependency, kinds, (left, right))) else {
        return;
    };
    let Some(assumed) = ints.discharge::<Cons<IntKind, Nil>>() else {
        return;
    };
    let Some(proven) = project_operator(site, edge, 0, proven_form, dependency) else {
        return;
    };
    if speculative {
        speculating.push((pc as u32, proven.row, generic));
    }
    rewrite::draft::<rewrite::QuickenIntKinds>(record, proven.row, assumed);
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
    operand
        .register_index()
        .is_some_and(|register| kinds.is_some_and(|kinds| kinds.speculating_at(pc, register)))
}

/// The guarded form of a register pair's operator record (`OPERANDS_GUARDED`): the same operator's
/// instance that tests the tags once and runs the proven one. Not listed in `speculating`: its guard
/// is the check, and its general form is the record's requicken target. A register and an int32
/// constant keep their int32 form, which tests one tag already.
fn specialize_guarded_operator(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    record: &mut RecordDraft,
    form: u8,
    acc: usize,
) {
    use lane_frame::{OPERANDS_GUARDED, OPERANDS_REGISTERS};
    if form == OPERANDS_REGISTERS
        && acc == 0
        && let Some(guarded) = project_operator(site, edge, 0, OPERANDS_GUARDED, PROGRAM_TEXT)
    {
        guarded.draft_into(record);
    }
}

/// Runs each `LoadConst` whose register the next record, a `Return`, returns as one record
/// (`return_constant_miss`). The `Return` record stays for jumps that reach it, and the
/// fused record's general return continues there.
pub(super) fn specialize_constant_returns(edge: SiteEdge<'_>, records: &mut [RecordDraft]) {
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
            && records[pc + 1].b != quench_runtime::bytecode::RETURN_NO_VALUES
        {
            quicken_constant_return(edge, pc, constant_return, &mut records[pc]);
        }
    }
}

/// Gives the `LoadConst` record at `pc` the constant return row `row`, installed under its leaf (`LOAD_CONST_ROW`).
fn quicken_constant_return(edge: SiteEdge<'_>, pc: usize, row: LaneRow, record: &mut RecordDraft) {
    const OP: u16 = quench_runtime::staged::LOAD_CONST_ROW;
    if let Some(row) = edge.quicken_decoded(pc, row, (OP, ACC_NONE, NO_OPERATOR)) {
        rewrite::draft::<rewrite::Quicken>(record, row, rewrite::UNCONDITIONAL);
    }
}

#[cfg(test)]
#[path = "operator_specialization/tests.rs"]
mod tests;
