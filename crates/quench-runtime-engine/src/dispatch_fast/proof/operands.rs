//! Proving functions of operands facts: each performs the test that establishes its fact and returns
//! `Proved` only when it holds.

use super::*;
use crate::dispatch_fast::*;
use crate::dispatch_fast::lane_frame::{OPERANDS_GUARDED, OPERANDS_REGISTERS};
use crate::dispatch_fast::operator_specialization::{
    OperatorSite, fixed_unary_handler, plain_row_accumulator, project_operator, proven_operand_form,
};
use crate::dispatch_fast::quickening::{PROGRAM_TEXT, SiteEdge};
use quench_rows::Dep;
use quench_runtime::bytecode::Operand;
use quench_runtime::vm::engine_types::RowKind;

/// One unit marker per fact, each a `Fact`: the markers name what a proving function establishes.
macro_rules! facts {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy)]
            pub(crate) struct $name;
            impl Fact for $name {}
        )+
    };
}

facts! {
    /// A unary row whose operator has a dedicated row, on a plain record.
    FixedUnaryOperator,
    /// An equality operator's row, which decides any operand pair.
    EqualityOperator,
    /// An operator row whose operand class the edge observed and accepted.
    OperatorOperands,
    /// An operator row whose operands the int32 kinds prove.
    ProvenOperands,
    /// The guarded row of a register pair.
    GuardedOperands,
    /// A `LoadConst` fused into the `Return` that returns it.
    ConstantReturn,
    /// A proved element row whose array's proof slot no other base of its loop takes.
    UnsharedArrayProof,
    /// A comparison jump whose register operands the int32 kinds prove.
    Int32Compare,
}

/// The fixed unary row of a plain unary record of kind `kind` (`quicken_fixed_unary`).
pub(crate) fn prove_fixed_unary(kind: RowKind, instruction: WideInstruction) -> Option<(LaneRow, Proved<FixedUnaryOperator>)> {
    const OP: u16 = quench_runtime::staged::UNARY_ROW;
    if plain_row_accumulator::<OP>(kind) != Some(0) {
        return None;
    }
    let row = fixed_unary_handler(instruction)?;
    Some((row, Proved::holds()))
}

/// The equality row of an equality `operator` for accumulator `acc` (`specialize_operator_record`).
pub(crate) fn prove_equality_row(acc: usize, operator: u32) -> Option<(LaneRow, Proved<EqualityOperator>)> {
    quench_runtime::vm::operations::equality_operator(operator)?;
    const OP: u16 = quench_runtime::bytecode::BINARY_ROW as u16;
    let row = match acc {
        0 => lane_row!(crate::dispatch_fast::lane_frame::equality_row::<OP, ACC_NONE>; OP, ACC_NONE),
        1 => lane_row!(crate::dispatch_fast::lane_frame::equality_row::<OP, ACC_B>; OP, ACC_B),
        _ => lane_row!(crate::dispatch_fast::lane_frame::equality_row::<OP, ACC_C>; OP, ACC_C),
    };
    Some((row, Proved::holds()))
}

/// The projected operator row of `site` at accumulator `acc` and operand `form` (`project_operator`).
pub(crate) fn prove_operator_row(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    acc: usize,
    form: u8,
    dependency: Dep,
) -> Option<(LaneRow, Proved<OperatorOperands>)> {
    let row = project_operator(site, edge, acc, form, dependency)?;
    Some((row, Proved::holds()))
}

/// The proven operand form of a record at `pc`, with its row's projection to follow (`proven_operand_form`).
pub(crate) fn prove_proven_operands(
    pc: usize,
    kinds: Option<&crate::dispatch_fast::int_kinds::IntKinds>,
    (form, acc): (u8, usize),
    (left, right): (Operand, Operand),
) -> Option<(u8, Proved<ProvenOperands>)> {
    let proven_form = proven_operand_form(pc, kinds, (form, acc), (left, right))?;
    Some((proven_form, Proved::holds()))
}

/// The guarded row of a register pair at accumulator 0 (`specialize_guarded_operator`).
pub(crate) fn prove_guarded_operator(
    site: OperatorSite,
    edge: SiteEdge<'_>,
    form: u8,
    acc: usize,
) -> Option<(LaneRow, Proved<GuardedOperands>)> {
    if form != OPERANDS_REGISTERS || acc != 0 {
        return None;
    }
    let row = project_operator(site, edge, 0, OPERANDS_GUARDED, PROGRAM_TEXT)?;
    Some((row, Proved::holds()))
}

/// The constant-return fusion of the `LoadConst` at `pc` and the `Return` after it (`specialize_constant_returns`).
pub(crate) fn prove_constant_return(
    records: &[RecordDraft],
    pc: usize,
    load: RowKind,
    ret: RowKind,
) -> Option<Proved<ConstantReturn>> {
    (records[pc].kind() == load
        && records[pc + 1].kind() == ret
        && records[pc + 1].a == records[pc].a
        && records[pc + 1].b != quench_runtime::bytecode::RETURN_NO_VALUES)
        .then(Proved::holds)
}

/// Whether the proved candidate at `base` of `index`'s loop shares its proof slot with another base (`specialize_proved_arrays`).
pub(crate) fn prove_unshared_array(
    candidates: &[(usize, LaneRow, u16, usize)],
    base: u16,
    index: usize,
) -> Option<Proved<UnsharedArrayProof>> {
    let slot = quench_runtime::tier_surface::ArrayStorageProofs::slot(base);
    let shared = candidates.iter().any(|&(_, _, other, other_index)| {
        other_index == index
            && other != base
            && quench_runtime::tier_surface::ArrayStorageProofs::slot(other) == slot
    });
    (!shared).then(Proved::holds)
}

/// The proven comparison jump of `record`, with its formed instance (`prove_compare_jumps`).
pub(crate) fn prove_int32_compare(
    record: &mut RecordDraft,
    constants: &[Value],
    proven: impl Fn(Operand) -> bool + Copy,
) -> Option<((LaneRow, LaneRow), Proved<Int32Compare>)> {
    let pair = crate::dispatch_fast::lane_frame::proven_compare_jump(record, constants, proven)?;
    Some((pair, Proved::holds()))
}
