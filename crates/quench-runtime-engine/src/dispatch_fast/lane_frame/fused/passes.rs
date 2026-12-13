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

pub(crate) use chains::fuse_chains;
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
