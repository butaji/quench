//! The chain installs of the fused records: each chain of `staged::FUSED_CHAINS` gets its record, its raw mask and
//! its direction (`fuse_chains`).

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

use super::pairs::table_bits;
use super::raw::{chain_link_raw, jump_targets, raw_out_link};

macro_rules! link {
    ($chain:expr, $k:literal) => {
        quench_runtime::staged::FUSED_CHAINS[$chain][$k]
    };
}
// Chain entries' record handlers for their step family (`FUSED_PLAIN`), expanded from `staged::with_fused_chains!`.
macro_rules! chains {
    ($([$l0:expr, $l1:expr, $l2:expr, $l3:expr]),* $(,)?) => {
        [$((
            [
                (|handler| plain_row::<{ $l0 }>(handler)) as fn(*const ()) -> bool,
                (|handler| plain_row::<{ $l1 }>(handler)) as fn(*const ()) -> bool,
                (|handler| plain_row::<{ $l2 }>(handler)) as fn(*const ()) -> bool,
                (|handler| if const { $l3 == quench_runtime::staged::NO_LINK } { true } else { plain_row::<{ $l3 }>(handler) }) as fn(*const ()) -> bool,
            ],
            if $l3 == quench_runtime::staged::NO_LINK { 3usize } else { 4 },
            chain_row::<{ $l0 }, { $l1 }, { $l2 }, { $l3 }, { quench_runtime::staged::FUSED_PLAIN }>(),
            quench_runtime::staged::chain_raw_eligible([$l0, $l1, $l2, $l3]),
            quench_runtime::staged::chain_keyed_links([$l0, $l1, $l2, $l3]),
            quench_runtime::staged::chain_last_row([$l0, $l1, $l2, $l3]),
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
            quench_runtime::staged::chain_raw_eligible(quench_runtime::staged::FUSED_CHAINS[$chain]),
            quench_runtime::staged::chain_keyed_links(quench_runtime::staged::FUSED_CHAINS[$chain]),
            quench_runtime::staged::chain_last_row(quench_runtime::staged::FUSED_CHAINS[$chain]),
        )),*]
    };
}

/// The plain chains' install table: derived directly from `staged::with_fused_chains!`.
fn plain_chain_table() -> [ChainRow; quench_runtime::staged::FUSED_CHAINS.len()] {
    quench_runtime::with_fused_chains!(chains)
}

/// The window chains' install table (`window_chains!`).
fn window_chain_table() -> [ChainRow; 2] {
    window_chains!(0, 1)
}

/// The raw mask of the chain of `length` records at `pc`: each eligible link whose producer's register the next
/// record takes raw (`chain_link_raw`), and the last link's raw-out bit (`raw_out_link`).
fn chain_raw_mask(
    records: &[LaneInstruction],
    decoded: &[quench_runtime::bytecode::WideInstruction],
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
    if eligible & (1 << out) != 0 && raw_out_link(records, decoded, live, targets, pc + length - 1)
    {
        raw |= 1 << out;
    }
    raw
}

/// The first chain of `plain`, then of `window`, whose links match the records from `pc` (each link's row test, within
/// the records), skipping chains containing any plain operator taking its own row later.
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
        pc + length <= records.len()
            && (0..*length).all(|k| {
                links[k](records[pc + k].handler)
                    && !super::super::super::uses_plain_operator_row(
                        records[pc + k].handler,
                        decoded[pc + k],
                    )
            })
    };
    let plain_match = table_bits(candidates)
        .map(|index| &plain[index])
        .find(matches);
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
/// handler in the function) gates it, as for `fuse_rows`. Returns each fused record's head and its last record.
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
        let mode = chain_mode_word(
            records,
            decoded,
            live,
            targets.as_ref(),
            raw_results,
            pc,
            chain,
        );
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
    decoded: &[quench_runtime::bytecode::WideInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    targets: Option<&quench_runtime::bitset::BitSet>,
    raw_results: bool,
    pc: usize,
    chain: &ChainRow,
) -> u64 {
    let &(_, length, _, eligible, keyed, last_row) = chain;
    // The raw mask: each eligible link whose producer's register the next record takes raw.
    let raw = if raw_results {
        chain_raw_mask(records, decoded, live, targets, pc, length, eligible, keyed)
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
