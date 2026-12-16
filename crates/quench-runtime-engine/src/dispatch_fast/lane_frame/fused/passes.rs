//! The install passes of the fused records: `fuse_chains` gives each chain its record and `fuse_rows`
//! each pair its record and settings (`mode`). Both are plain functions run once per function at install,
//! so the per-bytecode handlers they install (`fused.rs`) stay in their own codegen units.

use super::*;

#[path = "passes/chains.rs"]
mod chains;
#[path = "passes/pairs.rs"]
mod pairs;
#[path = "passes/raw.rs"]
mod raw;

pub(crate) use chains::{chain_closes_at, fuse_chains};
pub(crate) use pairs::fuse_rows;

/// The offset from a pair's (or a chain link's) first record to the record after its second one: the
/// record whose liveness (`masks.get`) proves the pair's register dead.
const AFTER_PAIR: usize = 2;
/// A window pair's install entry: its two window records, one per direction, whose image names its rows (`pair_holds`).
type WindowPair = [LaneRow; 2];
/// A fused pair's install entry (its rows are its records' image, `pair_holds`): its table mode, whether both rows (`numbers`)
/// and whether `B` (`number_b`) are Number operators, and its two records.
type FusedPair = (
    u8,
    bool,
    bool,
    [LaneRow; 2],
);
/// A chain's install entry (its links are its record's image, `chain_links`): its record handler, its raw-eligible and keyed link masks,
/// and its last row.
type ChainRow = (LaneRow, u8, u8, u16);

use crate::dispatch_fast::{
    operand_feedback::{OperandKinds, OperandKindsOps1},
    proof::Why,
    rewrite,
};
use quench_rows::Lattice;

/// Install both lengths through one edge. Only a store consuming the preceding
/// literal may inherit its kind. A cell whose tag is insufficient stays dynamic.
fn install(
    records: &mut [RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    pc: usize,
    mut row: LaneRow,
    mut mode: u64,
) {
    use quench_runtime::staged::{element_write_family, loads_constant};
    let first = &records[pc];
    let second = &records[pc + 1];
    if loads_constant(decoded[pc].op())
        && element_write_family(decoded[pc + 1].op())
        && first.a == second.a
        && let Some(kind) = OperandKinds::of_word(first.constant())
    {
        mode |= quench_runtime::staged::affine_store::AffineStore::install(decoded, pc).unwrap_or(0);
        mode |= u64::from(kind.join(OperandKinds::DENSE).0) << STORE_SHIFT;
    }
    if decoded[pc].op() == Op::IncDec && decoded[pc + 1].op() == Op::Jump
        && let Some(plan) = quench_runtime::staged::induction::RelationalAdd::install(decoded, pc)
    {
        mode |= plan;
        row = lane_row!(fused_rows; Op::IncDec as u16, Op::Jump as u16, false,
            quench_runtime::staged::FUSED_PLAIN, true);
    }
    if decoded[pc].op() == Op::WasmI32AddImmediate && decoded[pc + 1].op() == Op::WasmI32AddImmediate
        && let Some(plan) = quench_runtime::staged::induction::RelationalAdd::install(decoded, pc + 1)
    {
        mode |= plan;
        row = lane_row!(fused_rows; Op::WasmI32AddImmediate as u16, Op::WasmI32AddImmediate as u16,
            false, quench_runtime::staged::FUSED_PLAIN, true);
    }
    rewrite::draft(&mut records[pc], row, Why::FUSE.rule());
    records[pc].mode = mode;
}

/// First byte above the raw link mask. Zero requests dynamic feedback.
const STORE_SHIFT: u32 = quench_runtime::staged::RAW_SHIFT + u8::BITS;

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn stored_kind(mode: u64) -> Option<OperandKinds> {
    let kind = OperandKinds((mode >> STORE_SHIFT) as u8);
    (kind != OperandKinds::NONE).then_some(kind)
}
