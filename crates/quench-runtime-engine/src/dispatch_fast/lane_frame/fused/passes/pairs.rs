//! The pair installs of the fused records: each pair of `staged::FUSED_ROWS` gets its record and its settings `mode`
//! (`fuse_rows`).

use super::*;
use crate::dispatch_fast::proof::Why;

use super::raw::{jump_targets, raw_out_link};
use crate::dispatch_fast::rewrite;
use quench_rows::algebra::{Algebra, map};
use quench_rows::{Combinator, FunctionId, RowRef, Test, Trip};
use quench_runtime::staged::{family_count, family_indices, fusion_family, table_family};

// Pair entries' rows for their table family, expanded from `staged::with_fused_rows!`. The family is derived
// (`fusion_family`); a window pair's table record is its plain record (`table_family`).
macro_rules! pairs {
    ($(($a:path, $b:path)),* $(,)?) => {
        [$((
            const { fusion_family($a, $b) },
            // Both rows are Number operators: a raw `A` result is then only a Number's operand.
            const { $a.keeps_raw_number() && $b.keeps_raw_number() },
            // `B` is a Number operator, so its result may be a raw-out (`MODE_RAW_OUT`) producer.
            const { $b.keeps_raw_number() },
            [fused_row::<{ $a as u16 }, { $b as u16 }, { table_family(fusion_family($a, $b)) }>(false),
                fused_row::<{ $a as u16 }, { $b as u16 }, { table_family(fusion_family($a, $b)) }>(true)],
        )),*]
    };
}
// The window pairs: a pair whose first row is a window local's installs its window record
// (`FUSED_WINDOW`). The indices name `FUSED_ROWS` entries (`WINDOW_PAIR_TABLE` names them in order).
macro_rules! window_pairs {
    ($($pair:expr),*) => {
        [$(
            [fused_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].0 }, { quench_runtime::staged::FUSED_ROWS[$pair].1 }, { quench_runtime::staged::FUSED_WINDOW }>(false),
                fused_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].0 }, { quench_runtime::staged::FUSED_ROWS[$pair].1 }, { quench_runtime::staged::FUSED_WINDOW }>(true)]
        ),*]
    };
}

/// The number of `FUSED_ROWS` pairs whose family is `FUSED_WINDOW` (`fusion_family`).
const WINDOW_PAIR_COUNT: usize = family_count(quench_runtime::staged::FUSED_WINDOW);

/// The `FUSED_ROWS` pairs a window local's row may head: the entries whose family is `FUSED_WINDOW`, in table order.
const WINDOW_PAIRS: [usize; WINDOW_PAIR_COUNT] =
    family_indices(quench_runtime::staged::FUSED_WINDOW);

/// The window pairs as `FUSED_ROWS` bits, the candidates `window_pair_record` tests.
const WINDOW_PAIR_BITS: u128 = {
    let mut bits = 0;
    let mut k = 0;
    while k < WINDOW_PAIRS.len() {
        bits |= 1 << WINDOW_PAIRS[k];
        k += 1;
    }
    bits
};

/// The window pairs' install table (`window_pairs!`), built at compile time: one record pair per `WINDOW_PAIRS`
/// entry, in order. The argument count is `WINDOW_PAIR_COUNT`; a change to the family column that changes it is a
/// type error here.
static WINDOW_PAIR_TABLE: [WindowPair; WINDOW_PAIR_COUNT] =
    window_pairs!(WINDOW_PAIRS[0], WINDOW_PAIRS[1], WINDOW_PAIRS[2]);

/// The fused pairs' install table: derived directly from `staged::with_fused_rows!`, built at compile time.
static FUSED_PAIR_TABLE: [FusedPair; quench_runtime::staged::FUSED_ROWS.len()] =
    quench_runtime::with_fused_rows!(pairs);

/// The record and `mode` word of the window pair `first`, `second` (`WINDOW_PAIR_TABLE`), where one matches: its
/// window record at the second row's direction.
fn window_pair_record(
    window_pairs: &[WindowPair],
    first: RowKind,
    second: RowKind,
) -> Option<(LaneRow, u64)> {
    let window = window_pairs
        .iter()
        .find(|window| pair_holds(window[0], first, second, is_window_row))?;
    let direction = usize::from(jump_row_backward(second));
    let word = if direction == 1 {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    };
    Some((window[direction], word))
}

/// What the pair installs of one function read, gathered once per `fuse_rows`: its decoded instructions,
/// liveness (`live`), whether the view installs loop sites (every JS view; no Wasm view), whether it has raw results,
/// and its jump targets (`jump_targets`).
pub(super) struct PairInstall<'a> {
    pub(super) decoded: &'a [quench_runtime::bytecode::WideInstruction],
    pub(super) live: Option<&'a quench_runtime::compile::liveness::RegisterMasks>,
    pub(super) loop_sites: bool,
    pub(super) raw_results: bool,
    pub(super) targets: Option<quench_runtime::bitset::BitSet>,
}

/// Gives each record whose row and next record's row are a pair of `staged::FUSED_ROWS` the
/// pair's fused record (`fused_rows`); the next record keeps its own row. A `FUSED_DEAD_FIRST`
/// pair takes its fused record only where `liveness` proves `A`'s result register dead after
/// the pair and `B` names that register in no operand; otherwise it takes the `FUSED_PLAIN` record.
/// A pair whose `B` is a Number operator takes its raw-out settings (`MODE_RAW_OUT`) where `raw_out_link` holds.
/// A `FUSED_RAW` pair takes its raw record only where `raw_results` (no handler in the function) and
/// `B` reads `A`'s register with `A`'s register dead after it or overwritten by `B`.
/// Returns each fused record's head and its last record, which `derive_lane_view` reads for the accumulator carry.
pub(crate) fn fuse_rows(
    records: &mut [RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    loop_sites: bool,
    raw_results: bool,
) -> Vec<(usize, usize)> {
    let tables = FuseTables::new();
    let install = PairInstall {
        decoded,
        live,
        loop_sites,
        raw_results,
        targets: jump_targets(decoded, raw_results),
    };
    let mut fused_records = Vec::new();
    for pc in 0..records.len().saturating_sub(1) {
        let Some((row, word)) = fused_pair_record(records, &install, &tables, pc)
        else {
            continue;
        };
        rewrite::draft::<rewrite::Fuse>(&mut records[pc], row, rewrite::UNCONDITIONAL);
        records[pc].mode = word;
        fused_records.push((pc, pc + 1));
    }
    fused_records
}

/// The pair length: the record every pair fuses and every chain is measured beyond.
pub(super) const PAIR_LEN: usize = 2;

/// The tables a fusion pass reads: the window pairs and table pairs of `FUSED_ROWS`, and the plain and window chains.
pub(super) struct FuseTables {
    window_pairs: &'static [WindowPair; WINDOW_PAIR_COUNT],
    pairs: &'static [FusedPair; quench_runtime::staged::FUSED_ROWS.len()],
    pub(super) chains: &'static [ChainRow; quench_runtime::staged::FUSED_CHAINS.len()],
    pub(super) window_chains: &'static [ChainRow; super::chains::WINDOW_CHAIN_COUNT],
}

impl FuseTables {
    pub(super) fn new() -> Self {
        Self {
            window_pairs: &WINDOW_PAIR_TABLE,
            pairs: &FUSED_PAIR_TABLE,
            chains: &super::chains::PLAIN_CHAIN_TABLE,
            window_chains: &super::chains::WINDOW_CHAIN_TABLE,
        }
    }
}

/// A fused record: the record that replaces a run of records, its `mode` word, and the number of records it covers.
#[derive(Clone, Copy)]
pub(super) struct Fused {
    pub(super) row: LaneRow,
    pub(super) mode: u64,
    pub(super) len: usize,
}

/// A run of adjacent records in the lane algebra: its first record, its length, and the longest fused record it is.
#[derive(Clone, Copy)]
pub(super) struct PairRun {
    head: usize,
    len: usize,
    fused: Option<Fused>,
}

/// The lane records of a function as a row algebra: a row is the record at its index, and `seq` extends a run by one
/// record, keeping the longest fused record the run is (`LaneRecords::pair` for two, `LaneRecords::chain` for more).
pub(super) struct LaneRecords<'a> {
    pub(super) records: &'a [RecordDraft],
    pub(super) install: &'a PairInstall<'a>,
    pub(super) tables: &'a FuseTables,
}

impl LaneRecords<'_> {
    /// The fused record and its `mode` word of the pair at `pc`, `pc + 1`: a window pair's (`window_pair_record`),
    /// else a table pair's settings (`pair_settings`); `None` where the pair stays unfused.
    fn pair(&self, pc: usize) -> Option<(LaneRow, u64)> {
        let candidates = quench_runtime::staged::pair_candidates(
            self.install.decoded[pc].op(),
            self.install.decoded[pc + 1].op(),
        );
        if candidates == 0 {
            return None;
        }
        let (first, second) = (self.records[pc].kind(), self.records[pc + 1].kind());
        let window = candidates & WINDOW_PAIR_BITS != 0;
        let window = window.then(|| window_pair_record(self.tables.window_pairs, first, second));
        window.flatten().or_else(|| {
            let pair = table_bits(candidates)
                .map(|index| &self.tables.pairs[index])
                .find(|(_, _, _, fused)| pair_holds(fused[0], first, second, plain_row))?;
            pair_settings(self.records, self.install, pc, pair)
        })
    }
}

impl Algebra for LaneRecords<'_> {
    type Code = PairRun;
    fn row(&mut self, row: RowRef) -> PairRun {
        PairRun {
            head: usize::from(row.op),
            len: 1,
            fused: None,
        }
    }
    fn id(&mut self) -> PairRun {
        PairRun {
            head: 0,
            len: 0,
            fused: None,
        }
    }
    fn seq(&mut self, first: PairRun, then: PairRun) -> PairRun {
        match (first.len, then.len) {
            (0, _) => then,
            (_, 0) => first,
            (1, 1) => PairRun {
                head: first.head,
                len: PAIR_LEN,
                fused: self
                    .pair(first.head)
                    .map(|(row, mode)| Fused { row, mode, len: PAIR_LEN }),
            },
            (a, 1) => PairRun {
                head: first.head,
                len: a + 1,
                fused: self.chain(first.head, a + 1).or(first.fused),
            },
            (a, b) => PairRun {
                head: first.head,
                len: a + b,
                fused: None,
            },
        }
    }
    fn leave(&mut self) -> PairRun {
        unreachable!("a record run is a sequence of rows: it has no leave")
    }
    fn branch(&mut self, _test: Test, _taken: PairRun, _other: PairRun) -> PairRun {
        unreachable!("a record run is a sequence of rows: it has no branch")
    }
    fn loop_(&mut self, _trip: Trip, _body: PairRun) -> PairRun {
        unreachable!("a record run is a sequence of rows: it has no loop")
    }
    fn call(&mut self, _function: FunctionId) -> PairRun {
        unreachable!("a record run is a sequence of rows: it has no call")
    }
}

/// The longest fused record of the run of up to `leaves` records from `pc`: `Combinator::sequence` of their leaves,
/// mapped through `LaneRecords`. `None` where the run's index has no `RowRef` (`u16`).
pub(super) fn fused_run(
    records: &[RecordDraft],
    install: &PairInstall<'_>,
    tables: &FuseTables,
    pc: usize,
    leaves: usize,
) -> Option<Fused> {
    let end = (pc + leaves).min(records.len());
    u16::try_from(end).ok()?;
    let term = Combinator::sequence((pc..end).map(|at| RowRef::new(at as u16, 0)));
    map(&mut LaneRecords { records, install, tables }, &term).fused
}

/// The fused record and its `mode` word of the pair at `pc`, `pc + 1`.
fn fused_pair_record(
    records: &[RecordDraft],
    install: &PairInstall<'_>,
    tables: &FuseTables,
    pc: usize,
) -> Option<(LaneRow, u64)> {
    fused_run(records, install, tables, pc, PAIR_LEN).map(|fused| (fused.row, fused.mode))
}

/// Whether the records `first`, `second` run the two rows the pair record `fused` composes (its image,
/// `seq(a, b)`): `first` as `a` by `first_row` (a plain or a window row), `second` as `b`'s plain row.
fn pair_holds(fused: LaneRow, first: RowKind, second: RowKind, first_row: fn(RowKind, u16) -> bool) -> bool {
    fused
        .kind()
        .image()
        .as_pair()
        .is_some_and(|(a, b)| first_row(first, a) && plain_row(second, b))
}

/// The table indices of the set bits of `bits`, in order.
pub(super) fn table_bits(mut bits: u128) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let index = bits.trailing_zeros() as usize;
        bits &= bits.checked_sub(1)?;
        Some(index)
    })
}

/// Computes `(raw_first, raw_out)` bits for a pair whose table `mode` admits raw doubles.
fn pair_raw_bits(
    records: &[RecordDraft],
    install: &PairInstall<'_>,
    pc: usize,
    mode: u8,
    (numbers, number_b): (bool, bool),
) -> (bool, bool) {
    let raw = install.raw_results
        && mode == quench_runtime::staged::FUSED_RAW
        && numbers
        && raw_pair_reads(records, install.live, pc);
    let out = install.raw_results
        && number_b
        && raw_out_link(
            records,
            install.decoded,
            install.live,
            install.targets.as_ref(),
            pc + 1,
        );
    (raw, out)
}

/// The fused record and its settings for the pair at `pc`, `pc + 1` with table entry `pair`, or `None` where the
/// pair stays unfused.
fn pair_settings(
    records: &[RecordDraft],
    install: &PairInstall<'_>,
    pc: usize,
    pair: &FusedPair,
) -> Option<(LaneRow, u64)> {
    let &(mode, numbers, number_b, fused) = pair;
    let (first, second) = (records[pc].kind(), records[pc + 1].kind());
    let direction = usize::from(jump_row_backward(second));
    if pair_stays_unfused(
        records,
        install.decoded,
        pc,
        first,
        direction,
        install.loop_sites,
    ) {
        return None;
    }
    let dead_first = dead_first_pair(records, install.live, pc);
    let (raw, out) = pair_raw_bits(records, install, pc, mode, (numbers, number_b));
    let word = pair_word(mode, direction, dead_first, raw, out);
    Some((fused[direction], word))
}

/// Whether the pair at `pc` stays unfused: a plain `Binary` or fixed `Unary` record runs its own
/// dedicated operator row later, or, where the view installs loop sites (every JS view; no Wasm view),
/// a move/add of a constant at a hot OSR latch stays its own record (`install_loop_sites` reads the latch).
fn pair_stays_unfused(
    records: &[RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    pc: usize,
    first: RowKind,
    direction: usize,
    loop_sites: bool,
) -> bool {
    [pc, pc + 1]
        .into_iter()
        .any(|at| super::super::super::uses_plain_operator_row(records[at].kind(), decoded[at]))
        || (loop_sites
            && direction == 1
            && (plain_row(first, quench_runtime::bytecode::index::MOVE)
                || plain_row(first, quench_runtime::bytecode::index::WASM_I32_ADD_IMMEDIATE)))
}

/// The `mode` word of a fused pair record: its backward direction and the settings its table `mode` admits:
/// `FUSED_DEAD_FIRST` skips `A`'s write where `dead_first`, `FUSED_RAW` keeps `A`'s result raw where `raw`, and
/// `out` is the raw-out bit of `B`. Each is clear where its table mode does not hold.
const fn pair_word(mode: u8, direction: usize, dead_first: bool, raw: bool, out: bool) -> u64 {
    let mut word = if direction == 1 {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    };
    if mode == quench_runtime::staged::FUSED_DEAD_FIRST && dead_first {
        word |= quench_runtime::staged::MODE_DEAD_FIRST;
    }
    if mode == quench_runtime::staged::FUSED_RAW && raw {
        word |= quench_runtime::staged::raw_bit(0);
    }
    if out {
        word |= quench_runtime::staged::MODE_RAW_OUT;
    }
    word
}

/// Whether the pair at `pc`, `pc + 1` is a dead-first pair: `B` neither reads nor writes `A`'s register, and
/// nothing after the pair reads it (`liveness`).
fn dead_first_pair(
    records: &[RecordDraft],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    pc: usize,
) -> bool {
    let (first, second) = (&records[pc], &records[pc + 1]);
    second.a != first.a
        && second.b != first.a
        && second.c != first.a
        && live
            .and_then(|masks| masks.get(pc + AFTER_PAIR))
            .is_some_and(|after| {
                quench_runtime::compile::liveness::register_dead(after, usize::from(first.a))
            })
}

/// Whether the pair at `pc`, `pc + 1`'s `B` reads `A`'s register as an operand, with `A`'s register dead after the
/// pair or overwritten by `B`.
fn raw_pair_reads(
    records: &[RecordDraft],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    pc: usize,
) -> bool {
    let (producer, consumer) = (&records[pc], &records[pc + 1]);
    let reads = [consumer.b, consumer.c]
        .into_iter()
        .any(|field| Operand(field).register_index() == Some(producer.a));
    reads
        && (consumer.a == producer.a
            || live
                .and_then(|masks| masks.get(pc + AFTER_PAIR))
                .is_some_and(|after| {
                    quench_runtime::compile::liveness::register_dead(after, usize::from(producer.a))
                }))
}
