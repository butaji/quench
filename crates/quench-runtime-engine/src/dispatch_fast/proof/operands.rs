//! Proving functions of operands facts: each performs the engine's lookup and hands its answer to the edge, which
//! returns `Proven` only when the lookup answered.

use super::*;
use crate::dispatch_fast::*;
use crate::dispatch_fast::lane_frame::{OPERANDS_GUARDED, OPERANDS_REGISTERS};
use crate::dispatch_fast::operator_specialization::{
    OperatorSite, fixed_unary_handler, plain_row_accumulator, project_operator, proven_operand_form,
};
use crate::dispatch_fast::quickening::{PROGRAM_TEXT, SiteEdge};
use quench_edge::{self as edge, Found, ConstantReturn, UnsharedArrayProof};
use quench_edge::{
    EqualityTable, FixedUnaryTable, GuardedTable, Int32CompareTable, OperatorTable, ProvenFormTable, ReturnShape,
};
use quench_edge::prove_found;
use quench_rows::Dep;
use quench_runtime::bytecode::Operand;
use quench_runtime::vm::engine_types::RowKind;

/// The fixed unary row of a plain unary record of kind `kind` (`quicken_fixed_unary`).
pub(crate) fn prove_fixed_unary(
    kind: RowKind,
    instruction: WideInstruction,
) -> Option<(LaneRow, Proven<Found<FixedUnaryTable>>)> {
    const OP: u16 = quench_runtime::bytecode::index::UNARY;
    let row = (plain_row_accumulator::<OP>(kind) == Some(0))
        .then(|| fixed_unary_handler(instruction))
        .flatten();
    prove_found(kind.0 as u32, row)
}

/// The equality row of an equality `operator` for accumulator `acc` (`specialize_operator_record`).
pub(crate) fn prove_equality_row(acc: usize, operator: u32) -> Option<(LaneRow, Proven<Found<EqualityTable>>)> {
    let row = quench_runtime::vm::operations::equality_operator(operator).map(|_| equality_row_at(acc));
    prove_found(operator, row)
}

/// The equality row of accumulator `acc`, the row the edge's table answers with.
fn equality_row_at(acc: usize) -> LaneRow {
    const OP: u16 = quench_runtime::bytecode::index::BINARY as u16;
    match acc {
        0 => lane_row!(crate::dispatch_fast::lane_frame::equality_row::<OP, ACC_NONE>; OP, ACC_NONE),
        1 => lane_row!(crate::dispatch_fast::lane_frame::equality_row::<OP, ACC_B>; OP, ACC_B),
        _ => lane_row!(crate::dispatch_fast::lane_frame::equality_row::<OP, ACC_C>; OP, ACC_C),
    }
}

/// The projected operator row of `site` at accumulator `acc` and operand `form` (`project_operator`).
pub(crate) fn prove_operator_row(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    acc: usize,
    form: u8,
    dependency: Dep,
) -> Option<(LaneRow, Proven<Found<OperatorTable>>)> {
    let row = project_operator(site, edge, acc, form, dependency);
    prove_found(u32::from(form), row)
}

/// The proven operand form of a record at `pc`, with its row's projection to follow (`proven_operand_form`).
pub(crate) fn prove_proven_operands(
    pc: usize,
    kinds: Option<&crate::dispatch_fast::int_kinds::IntKinds>,
    (form, acc): (u8, usize),
    (left, right): (Operand, Operand),
) -> Option<(u8, Proven<Found<ProvenFormTable>>)> {
    let proven_form = proven_operand_form(pc, kinds, (form, acc), (left, right));
    prove_found(pc as u32, proven_form)
}

/// The guarded row of a register pair at accumulator 0 (`specialize_guarded_operator`).
pub(crate) fn prove_guarded_operator(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    form: u8,
    acc: usize,
) -> Option<(LaneRow, Proven<Found<GuardedTable>>)> {
    let guarded = form == OPERANDS_REGISTERS && acc == 0;
    let row = guarded.then(|| project_operator(site, edge, 0, OPERANDS_GUARDED, PROGRAM_TEXT)).flatten();
    prove_found(u32::from(form), row)
}

/// The constant-return fusion of the `LoadConst` at `pc` and the `Return` after it (`specialize_constant_returns`).
pub(crate) fn prove_constant_return(
    records: &[RecordDraft],
    pc: usize,
    load: RowKind,
    ret: RowKind,
) -> Option<Proven<ConstantReturn>> {
    let (first, second) = (records.get(pc)?, records.get(pc + 1)?);
    edge::prove_constant_return(ReturnShape {
        loads: first.kind() == load,
        returns: second.kind() == ret,
        same_register: second.a == first.a,
        returns_value: second.b != quench_runtime::bytecode::RETURN_NO_VALUES,
    })
}

/// Whether the proved candidate at `base` of `index`'s loop shares its proof slot with another base
/// (`specialize_proved_arrays`): the proof holds of the count of such sharers.
pub(crate) fn prove_unshared_array(
    candidates: &[(usize, LaneRow, u16, usize)],
    base: u16,
    index: usize,
) -> Option<Proven<UnsharedArrayProof>> {
    let slot = quench_runtime::tier_surface::ArrayStorageProofs::slot(base);
    let sharers = candidates
        .iter()
        .filter(|&&(_, _, other, other_index)| {
            other_index == index
                && other != base
                && quench_runtime::tier_surface::ArrayStorageProofs::slot(other) == slot
        })
        .count();
    edge::prove_unshared_array(sharers)
}

/// The proven comparison jump of `record`, with its formed instance (`prove_compare_jumps`).
pub(crate) fn prove_int32_compare(
    record: &mut RecordDraft,
    constants: &[Value],
    proven: impl Fn(Operand) -> bool + Copy,
) -> Option<((LaneRow, LaneRow), Proven<Found<Int32CompareTable>>)> {
    let key = record.imm() as u32;
    let pair = crate::dispatch_fast::lane_frame::proven_compare_jump(record, constants, proven);
    prove_found(key, pair)
}
