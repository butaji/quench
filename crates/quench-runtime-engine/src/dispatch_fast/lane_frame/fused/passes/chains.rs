//! The chain installs of the fused records: each chain of `staged::FUSED_CHAINS` gets its record, its raw mask and
//! its direction (`fuse_chains`).

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

use super::pairs::table_bits;
use super::raw::{chain_link_raw, jump_targets, raw_out_link};

macro_rules! link {
    ($chain:literal, $k:literal) => {
        quench_runtime::staged::FUSED_CHAINS[chain_index($chain)][$k]
    };
}
// Chain `$chain`'s record handler for its step family (`FUSED_PLAIN`, or `FUSED_WINDOW` for a window chain).
// Its raw mask and direction are the record's `mode` word, written per record below, so one instance serves every mask.
macro_rules! chains {
    ($($chain:literal),*) => {
        [$((
            [
                (|handler| plain_row::<{ link!($chain, 0) }>(handler)) as fn(*const ()) -> bool,
                (|handler| plain_row::<{ link!($chain, 1) }>(handler)) as fn(*const ()) -> bool,
                (|handler| plain_row::<{ link!($chain, 2) }>(handler)) as fn(*const ()) -> bool,
                (|handler| if const { link!($chain, 3) == quench_runtime::staged::NO_LINK } { true } else { plain_row::<{ link!($chain, 3) }>(handler) }) as fn(*const ()) -> bool,
            ],
            if link!($chain, 3) == quench_runtime::staged::NO_LINK { 3usize } else { 4 },
            chain_row::<{ link!($chain, 0) }, { link!($chain, 1) }, { link!($chain, 2) }, { link!($chain, 3) }, { quench_runtime::staged::FUSED_PLAIN }>(),
            quench_runtime::staged::chain_raw_eligible(quench_runtime::staged::FUSED_CHAINS[chain_index($chain)]),
            quench_runtime::staged::chain_keyed_links(quench_runtime::staged::FUSED_CHAINS[chain_index($chain)]),
            quench_runtime::staged::chain_last_row(quench_runtime::staged::FUSED_CHAINS[chain_index($chain)]),
        )),*]
    };
}
// The window chains: a chain whose first row is a window local's (`FLAG_WINDOW`) installs its window
// record (`FUSED_WINDOW`), whose links all run at the window's flag. The indices name `FUSED_CHAINS`.
macro_rules! window_chains {
    ($($chain:literal),*) => {
        [$((
            [
                (|handler| is_window_row::<{ link!($chain, 0) }>(handler)) as fn(*const ()) -> bool,
                (|handler| plain_row::<{ link!($chain, 1) }>(handler)) as fn(*const ()) -> bool,
                (|handler| plain_row::<{ link!($chain, 2) }>(handler)) as fn(*const ()) -> bool,
                (|handler| if const { link!($chain, 3) == quench_runtime::staged::NO_LINK } { true } else { plain_row::<{ link!($chain, 3) }>(handler) }) as fn(*const ()) -> bool,
            ],
            if link!($chain, 3) == quench_runtime::staged::NO_LINK { 3usize } else { 4 },
            chain_row::<{ link!($chain, 0) }, { link!($chain, 1) }, { link!($chain, 2) }, { link!($chain, 3) }, { quench_runtime::staged::FUSED_WINDOW }>(),
            quench_runtime::staged::chain_raw_eligible(quench_runtime::staged::FUSED_CHAINS[chain_index($chain)]),
            quench_runtime::staged::chain_keyed_links(quench_runtime::staged::FUSED_CHAINS[chain_index($chain)]),
            quench_runtime::staged::chain_last_row(quench_runtime::staged::FUSED_CHAINS[chain_index($chain)]),
        )),*]
    };
}

/// The plain chains' install table: `chains!` over the indices of `FUSED_CHAINS`.
fn plain_chain_table() -> [ChainRow; 64] {
    const {
        assert!(
            quench_runtime::staged::FUSED_CHAINS.len() <= 64,
            "`chains!` covers 64 chains; add indices"
        )
    };
    chains!(
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47,
        48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63
    )
}

/// The window chains' install table (`window_chains!`).
fn window_chain_table() -> [ChainRow; 2] {
    window_chains!(0, 1)
}

/// The raw mask of the chain of `length` records at `pc`: each eligible link whose producer's register the next
/// record takes raw (`chain_link_raw`), and the last link's raw-out bit (`raw_out_link`).
fn chain_raw_mask(
    records: &[LaneInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    targets: Option<&quench_runtime::bitset::BitSet>,
    pc: usize,
    length: usize,
    eligible: u8,
    keyed: u8,
) -> usize {
    let mut raw = 0usize;
    for k in 0..length - 1 {
        if eligible & (1 << k) != 0 && chain_link_raw(records, live, pc + k, keyed & (1 << k) != 0)
        {
            raw |= 1 << k;
        }
    }
    // The last link's raw-out bit (`CHAIN_RAW_OUT`): the record after the chain reads it as a Number.
    let out = quench_runtime::staged::CHAIN_RAW_OUT;
    if eligible & (1 << out) != 0 && raw_out_link(records, live, targets, pc + length - 1) {
        raw |= 1 << out;
    }
    raw
}

/// The first chain of `plain`, then of `window`, whose links match the records from `pc` (each link's row test, within
/// the records).
fn matching_chain<'a>(
    plain: &'a [ChainRow],
    window: &'a [ChainRow],
    records: &[LaneInstruction],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    pc: usize,
) -> Option<&'a ChainRow> {
    let ops = decoded.get(pc..pc + quench_runtime::staged::CHAIN_FIXED_LINKS)?;
    let ops = std::array::from_fn(|link| ops[link].op());
    let candidates = u128::from(quench_runtime::staged::chain_candidates(ops));
    let matches = |(links, length, ..): &&ChainRow| {
        pc + length <= records.len() && (0..*length).all(|k| links[k](records[pc + k].handler))
    };
    let plain_match = table_bits(candidates).map(|index| &plain[index]).find(matches);
    plain_match.or_else(|| {
        table_bits(candidates)
            .filter_map(|index| window.get(index))
            .find(matches)
    })
}

/// Gives each record that starts a run of records whose rows are a chain of
/// `staged::FUSED_CHAINS` the chain's record (`chain_rows`). Runs before `fuse_rows`, so a
/// chain wins over the pair at its head; the later records keep their own rows for jumps
/// into them. A chain whose middle record is a jump target still fuses: the jump enters at
/// that record's own row. A link keeps its double result raw (its `mode` raw mask, `raw_bit`) where
/// `chain_raw_links` allows it and `chain_link_raw` holds for the record; `raw_results` (no
/// handler in the function) gates it, as for `fuse_rows`. Returns each fused record's head and last record.
pub(crate) fn fuse_chains(
    records: &mut [LaneInstruction],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    raw_results: bool,
) -> Vec<(usize, usize)> {
    if const { quench_runtime::staged::FUSED_CHAINS.is_empty() } {
        return Vec::new();
    }
    let targets = jump_targets(decoded, raw_results);
    let window_chains = window_chain_table();
    let chains = plain_chain_table();
    let mut fused_records = Vec::new();
    for pc in 0..records.len() {
        let Some(chain) = matching_chain(&chains, &window_chains, records, decoded, pc) else {
            continue;
        };
        let &(_, length, handler, ..) = chain;
        let mode = chain_mode_word(records, live, targets.as_ref(), raw_results, pc, chain);
        records[pc].handler = handler as *const ();
        records[pc].mode = mode;
        fused_records.push((pc, pc + length - 1));
    }
    fused_records
}

/// The `mode` word of the chain `chain` at `pc`: its raw mask (`chain_raw_mask`, where `raw_results`), and its backward
/// direction, which a chain whose last link is a jump takes from that record's distance (`MODE_BACKWARD`).
fn chain_mode_word(
    records: &[LaneInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    targets: Option<&quench_runtime::bitset::BitSet>,
    raw_results: bool,
    pc: usize,
    chain: &ChainRow,
) -> u64 {
    let &(_, length, _, eligible, keyed, last_row) = chain;
    // The raw mask: each eligible link whose producer's register the next record takes raw.
    let raw = if raw_results {
        chain_raw_mask(records, live, targets, pc, length, eligible, keyed)
    } else {
        0
    };
    // A chain whose last link is a jump takes its direction from that record's distance (`MODE_BACKWARD`).
    let backward = if jumps_by_row(quench_runtime::staged::row_op(last_row))
        && records[pc + length - 1].jump() <= 0
    {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    };
    quench_runtime::staged::raw_mask_word(raw as u8) | backward
}
