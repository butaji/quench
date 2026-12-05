//! The install passes of the fused records: `fuse_chains` gives each chain its record and `fuse_rows`
//! each pair its record and settings (`mode`). Both are plain functions run once per function at install,
//! so the per-bytecode handlers they install (`fused.rs`) stay in their own codegen units.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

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
/// The `EQUALITY_FORMS` form of a fixed equality whose right operand is a constant that is no int32.
const EQUALITY_CONSTANT_FORM: u8 = 2;
/// A window pair's install entry: its two row tests, the direction test of its second row, and its two window records.
type WindowPair = (
    fn(*const ()) -> bool,
    fn(*const ()) -> bool,
    fn(*const ()) -> bool,
    [Handler; 2],
);
/// A fused pair's install entry: the two row tests and direction test, its table mode, whether both rows (`numbers`)
/// and whether `B` (`number_b`) are Number operators, and its two records.
type FusedPair = (
    fn(*const ()) -> bool,
    fn(*const ()) -> bool,
    fn(*const ()) -> bool,
    u8,
    bool,
    bool,
    [Handler; 2],
);
/// A chain's install entry: its link row tests, its length, its record handler, its raw-eligible and keyed link masks,
/// and its last row.
type ChainRow = ([fn(*const ()) -> bool; 4], usize, Handler, u8, u8, u16);

/// `chains!` index `chain` within `staged::FUSED_CHAINS` (past its end, entry 0 again).
const fn chain_index(chain: usize) -> usize {
    if chain < quench_runtime::staged::FUSED_CHAINS.len() {
        chain
    } else {
        0
    }
}
