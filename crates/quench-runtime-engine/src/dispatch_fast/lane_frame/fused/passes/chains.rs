//! The chain installs of the fused records: each chain of `staged::FUSED_CHAINS` gets its record, its raw mask and
//! its direction (`fuse_chains`).

use super::*;

use super::pairs::{FuseTables, Fused, LaneRecords, PAIR_LEN, PairInstall, fused_run, table_bits};
use super::raw::{chain_link_raw, jump_targets, raw_out_link};
use crate::dispatch_fast::rewrite;

macro_rules! link {
    ($chain:expr, $k:literal) => {
        quench_runtime::staged::FUSED_CHAINS[$chain][$k]
    };
}
// Chain entries' record handlers for their step family (`FUSED_PLAIN`), expanded from `staged::with_fused_chains!`.
macro_rules! chains {
    ($([$l0:expr, $l1:expr, $l2:expr, $l3:expr]),* $(,)?) => {
        [$((
            chain_row::<{ $l0 }, { $l1 }, { $l2 }, { $l3 }, { quench_runtime::staged::FUSED_PLAIN }>(),
            quench_runtime::staged::chain_raw_eligible([$l0, $l1, $l2, $l3]),
            quench_runtime::staged::chain_keyed_links([$l0, $l1, $l2, $l3]),
            quench_runtime::staged::chain_last_row([$l0, $l1, $l2, $l3]),
        )),*]
    };
}
/// The number of `FUSED_CHAINS` entries whose family is `FUSED_WINDOW` (`chain_family`).
pub(super) const WINDOW_CHAIN_COUNT: usize =
    quench_runtime::staged::chain_family_count(quench_runtime::staged::FUSED_WINDOW);

/// The `FUSED_CHAINS` entries a window local's row may head, in table order.
const WINDOW_CHAINS: [usize; WINDOW_CHAIN_COUNT] =
    quench_runtime::staged::chain_family_indices(quench_runtime::staged::FUSED_WINDOW);

// The window chains: a chain whose first row is a window local's (`FLAG_WINDOW`) installs its window
// record (`FUSED_WINDOW`), whose links all run at the window's flag. The indices name `FUSED_CHAINS`.
macro_rules! window_chains {
    ($($chain:expr),*) => {
        [$((
            chain_row::<{ link!($chain, 0) }, { link!($chain, 1) }, { link!($chain, 2) }, { link!($chain, 3) }, { quench_runtime::staged::FUSED_WINDOW }>(),
            quench_runtime::staged::chain_raw_eligible(quench_runtime::staged::FUSED_CHAINS[$chain]),
            quench_runtime::staged::chain_keyed_links(quench_runtime::staged::FUSED_CHAINS[$chain]),
            quench_runtime::staged::chain_last_row(quench_runtime::staged::FUSED_CHAINS[$chain]),
        )),*]
    };
}

/// The plain chains' install table: derived directly from `staged::with_fused_chains!`, built at compile time.
pub(super) static PLAIN_CHAIN_TABLE: [ChainRow; quench_runtime::staged::FUSED_CHAINS.len()] =
    quench_runtime::with_fused_chains!(chains);

/// The window chains' install table (`window_chains!`), in `WINDOW_CHAINS` order, built at compile time.
pub(super) static WINDOW_CHAIN_TABLE: [ChainRow; WINDOW_CHAIN_COUNT] =
    window_chains!(WINDOW_CHAINS[0], WINDOW_CHAINS[1]);

/// The opcodes a chain record runs, in order: the links of its image (`seq` of leaves), up to its last.
fn chain_links(row: LaneRow) -> ([u16; quench_rows::image::CHAIN_LINKS], usize) {
    let links = row.kind().image().as_chain().unwrap_or([quench_rows::image::NO_OP; quench_rows::image::CHAIN_LINKS]);
    (links, links.iter().take_while(|op| **op != quench_rows::image::NO_OP).count())
}

/// The raw mask of the chain of `length` records at `pc`: each eligible link whose producer's register the next
/// record takes raw (`chain_link_raw`), and the last link's raw-out bit (`raw_out_link`).
fn chain_raw_mask(
    records: &[RecordDraft],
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

impl LaneRecords<'_> {
    /// The fused record of the chain of exactly `len` records from `head` (`seq` of its rows): a plain chain the chain
    /// table names, else a window chain whose first row is a window local. `None` where no chain matches.
    pub(super) fn chain(&self, head: usize, len: usize) -> Option<Fused> {
        let ops = self.install.decoded.get(head..head + quench_runtime::staged::CHAIN_FIXED_LINKS)?;
        let ops = std::array::from_fn(|link| ops[link].op());
        let candidates = u128::from(quench_runtime::staged::chain_candidates(ops));
        let plain = table_bits(candidates)
            .map(|index| &self.tables.chains[index])
            .find(|chain| self.holds(chain, head, len, plain_row));
        let window = WINDOW_CHAINS
            .iter()
            .zip(self.tables.window_chains)
            .filter(|(index, _)| candidates & (1u128 << **index) != 0)
            .map(|(_, chain)| chain)
            .find(|chain| self.holds(chain, head, len, is_window_row));
        let chain = plain.or(window)?;
        let mode = chain_mode_word(
            self.records,
            self.install.decoded,
            self.install.live,
            self.install.targets.as_ref(),
            self.install.raw_results,
            head,
            chain,
        );
        Some(Fused { row: chain.0, mode, len })
    }

    /// Whether the chain's links are the `len` records from `head`: its first row by `first_row`, the rest as plain rows,
    /// none of them a plain operator taking its own row later.
    fn holds(&self, chain: &ChainRow, head: usize, len: usize, first_row: fn(RowKind, u16) -> bool) -> bool {
        let (links, length) = chain_links(chain.0);
        length == len
            && links[..length].iter().enumerate().all(|(k, op)| {
                let kind = self.records[head + k].kind();
                let row_holds = if k == 0 { first_row(kind, *op) } else { plain_row(kind, *op) };
                row_holds && !super::super::super::uses_plain_operator_row(kind, self.install.decoded[head + k])
            })
    }
}

/// Gives each record that starts a run of records whose rows are a chain of
/// `staged::FUSED_CHAINS` the chain's record (`chain_rows`). Runs before `fuse_rows`, so a
/// chain wins over the pair at its head; the later records keep their own rows for jumps
/// into them. A chain whose middle record is a jump target still fuses: the jump enters at
/// that record's own row. A link keeps its double result raw (its `mode` raw mask, `raw_bit`) where
/// `chain_raw_links` allows it and `chain_link_raw` holds for the record; `raw_results` (no
/// handler in the function) gates it, as for `fuse_rows`. Returns each fused record's head and its last record.
pub(crate) fn fuse_chains(
    records: &mut [RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    raw_results: bool,
) -> Vec<(usize, usize)> {
    if const { quench_runtime::staged::FUSED_CHAINS.is_empty() } {
        return Vec::new();
    }
    // The chain pass reads no pair settings: `loop_sites` gates a pair's own record alone.
    let install = PairInstall {
        decoded,
        live,
        loop_sites: false,
        raw_results,
        targets: jump_targets(decoded, raw_results),
    };
    let tables = FuseTables::new();
    let mut fused_records = Vec::new();
    for pc in 0..records.len() {
        let chain = fused_run(records, &install, &tables, pc, quench_rows::image::CHAIN_LINKS)
            .filter(|fused| fused.len > PAIR_LEN);
        let Some(fused) = chain else {
            continue;
        };
        rewrite::draft::<rewrite::Fuse>(&mut records[pc], fused.row, rewrite::UNCONDITIONAL);
        records[pc].mode = fused.mode;
        fused_records.push((pc, pc + fused.len - 1));
    }
    fused_records
}

/// The `mode` word of the chain `chain` at `pc`: its raw mask (`chain_raw_mask`, where `raw_results`), and its backward
/// direction, which a chain whose last link is a jump takes from that record's distance (`MODE_BACKWARD`).
fn chain_mode_word(
    records: &[RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    targets: Option<&quench_runtime::bitset::BitSet>,
    raw_results: bool,
    pc: usize,
    chain: &ChainRow,
) -> u64 {
    let &(row, eligible, keyed, last_row) = chain;
    let (_, length) = chain_links(row);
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
