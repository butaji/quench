//! The pair installs of the fused records: each pair of `staged::FUSED_ROWS` gets its record and its settings `mode`
//! (`fuse_rows`), and a fixed equality its own record (`equality_fusion`).

use super::*;
use quench_runtime::bytecode::OperandRef;

use super::raw::{jump_targets, raw_out_link};
use crate::dispatch_fast::rewrite;

/// The row of `Binary` then the truth jump `jump` with fixed equality `code` (`equality_fusion`).
fn equality_handler(jump: u16, code: ComparisonCode) -> Option<LaneRow> {
    let table = quench_runtime::staged::EQUALITY_JUMP_ROWS
        .iter()
        .position(|row| *row == jump)?;
    Some(EQUALITY_JUMPS[table][usize::from(code.equality_code()) - 1])
}

/// The fixed equality of the pair `a` then `b` (`plain_equality`): a `Binary` `a` whose operator and right operand
/// are fixed here, then a truth jump `b`. Returns the `ComparisonCode` and the record's `mode` word, which
/// holds an int32 right constant from `EQUALITY_IMMEDIATE_SHIFT`. `None` for any other pair, including a `Binary`
/// flagged result or a left constant, which the generic pair keeps.
fn equality_fusion(
    a: quench_runtime::bytecode::WideInstruction,
    b: quench_runtime::bytecode::WideInstruction,
    constants: &[Value],
) -> Option<(ComparisonCode, u64)> {
    use quench_runtime::bytecode::OperandKind::Register;
    if a.op() as u16 != quench_runtime::staged::BINARY_ROW
        || a.result_flags() != 0
        || !quench_runtime::staged::EQUALITY_JUMP_ROWS.contains(&(b.op() as u16))
    {
        return None;
    }
    if a.operand_b().kind() != Some(Register) {
        return None;
    }
    let right = a.operand_c();
    let (form, word) = match right.decode()? {
        OperandRef::Register(_) => (RightForm::Register, 0),
        OperandRef::Constant(index) => match constants.get(usize::from(index))?.as_int() {
            Some(int) => (
                RightForm::Int32,
                u64::from(int as u32) << EQUALITY_IMMEDIATE_SHIFT,
            ),
            None => (RightForm::Constant, 0),
        },
        _ => return None,
    };
    Some((ComparisonCode::equality(a.binary_operator(), form)?, word))
}

// Pair entries' rows for their step family, expanded from `staged::with_fused_rows!`.
macro_rules! pairs {
    ($(($a:path, $b:path, $mode:path)),* $(,)?) => {
        [$((
            (|kind| plain_row::<{ $a as u16 }>(kind)) as fn(RowKind) -> bool,
            (|kind| plain_row::<{ $b as u16 }>(kind)) as fn(RowKind) -> bool,
            jump_row_backward::<{ $b as u16 }> as fn(RowKind) -> bool,
            $mode,
            // Both rows are Number operators: a raw `A` result is then only a Number's operand.
            const { quench_runtime::staged::number_operator($a)
                && quench_runtime::staged::number_operator($b) },
            // `B` is a Number operator, so its result may be a raw-out (`MODE_RAW_OUT`) producer.
            const { quench_runtime::staged::number_operator($b) },
            [fused_row::<{ $a as u16 }, { $b as u16 }, { $mode }>(false),
                fused_row::<{ $a as u16 }, { $b as u16 }, { $mode }>(true)],
        )),*]
    };
}
// The window pairs: a pair whose first row is a window local's installs its window record
// (`FUSED_WINDOW`). The indices name `FUSED_ROWS` (its plain local-read and local-store pairs with a jump).
macro_rules! window_pairs {
    ($($pair:expr),*) => {
        [$((
            (|kind| is_window_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].0 }>(kind)) as fn(RowKind) -> bool,
            (|kind| plain_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].1 }>(kind)) as fn(RowKind) -> bool,
            jump_row_backward::<{ quench_runtime::staged::FUSED_ROWS[$pair].1 }> as fn(RowKind) -> bool,
            [fused_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].0 }, { quench_runtime::staged::FUSED_ROWS[$pair].1 }, { quench_runtime::staged::FUSED_WINDOW }>(false),
                fused_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].0 }, { quench_runtime::staged::FUSED_ROWS[$pair].1 }, { quench_runtime::staged::FUSED_WINDOW }>(true)],
        )),*]
    };
}

/// The `FUSED_ROWS` pairs a window local's row may head (`window_pairs!`).
const WINDOW_PAIRS: [usize; 4] = [31, 34, 35, 63];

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

/// The window pairs' install table (`window_pairs!`).
fn window_pair_table() -> [WindowPair; WINDOW_PAIRS.len()] {
    window_pairs!(
        WINDOW_PAIRS[0],
        WINDOW_PAIRS[1],
        WINDOW_PAIRS[2],
        WINDOW_PAIRS[3]
    )
}

/// The fused pairs' install table: derived directly from `staged::with_fused_rows!`.
fn fused_pair_table() -> [FusedPair; quench_runtime::staged::FUSED_ROWS.len()] {
    quench_runtime::with_fused_rows!(pairs)
}

/// The fixed-equality record of the pair at `pc` and its `mode` word (`equality_fusion`, `equality_handler`), where the
/// plain pair admits one.
fn equality_record(
    decoded: &[quench_runtime::bytecode::WideInstruction],
    constants: &[Value],
    pc: usize,
    mode: u8,
) -> Option<(LaneRow, u64)> {
    if mode != quench_runtime::staged::FUSED_PLAIN {
        return None;
    }
    let (code, word) = equality_fusion(decoded[pc], decoded[pc + 1], constants)?;
    Some((equality_handler(decoded[pc + 1].op() as u16, code)?, word))
}

/// The record and `mode` word of the window pair `first`, `second` (`window_pair_table`), where one matches: its
/// window record at the second row's direction.
fn window_pair_record(
    window_pairs: &[WindowPair],
    first: RowKind,
    second: RowKind,
) -> Option<(LaneRow, u64)> {
    let (_, _, backward, window) = window_pairs
        .iter()
        .find(|(a, b, _, _)| a(first) && b(second))?;
    let direction = usize::from(backward(second));
    let word = if direction == 1 {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    };
    Some((window[direction], word))
}

/// What the pair installs of one function read, gathered once per `fuse_rows`: its decoded instructions, constants,
/// liveness (`live`), whether the view installs loop sites (every JS view; no Wasm view), whether it has raw results,
/// and its jump targets (`jump_targets`).
struct PairInstall<'a> {
    decoded: &'a [quench_runtime::bytecode::WideInstruction],
    constants: &'a [Value],
    live: Option<&'a quench_runtime::compile::liveness::RegisterMasks>,
    loop_sites: bool,
    raw_results: bool,
    targets: Option<quench_runtime::bitset::BitSet>,
}

/// Gives each record whose row and next record's row are a pair of `staged::FUSED_ROWS` the
/// pair's fused record (`fused_rows`); the next record keeps its own row. A `FUSED_DEAD_FIRST`
/// pair takes its fused record only where `liveness` proves `A`'s result register dead after
/// the pair and `B` names that register in no operand; otherwise it takes the `FUSED_PLAIN` record.
/// A pair whose `B` is a Number operator takes its raw-out settings (`MODE_RAW_OUT`) where `raw_out_link` holds.
/// A `FUSED_RAW` pair takes its raw record only where `raw_results` (no handler in the function) and
/// `B` reads `A`'s register with `A`'s register dead after it or overwritten by `B`. A `Binary` equality then a
/// truth jump takes its fixed-equality record (`equality_fusion`), its operator and int32 constant fixed at install.
/// Returns each fused record's head and its last record, which `derive_lane_view` reads for the accumulator carry.
pub(crate) fn fuse_rows(
    records: &mut [RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    constants: &[Value],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    loop_sites: bool,
    raw_results: bool,
) -> Vec<(usize, usize)> {
    let window_pairs = window_pair_table();
    let pairs = fused_pair_table();
    let install = PairInstall {
        decoded,
        constants,
        live,
        loop_sites,
        raw_results,
        targets: jump_targets(decoded, raw_results),
    };
    let mut fused_records = Vec::new();
    for pc in 0..records.len().saturating_sub(1) {
        let Some((row, word)) = fused_pair_record(records, &install, &window_pairs, &pairs, pc)
        else {
            continue;
        };
        rewrite::draft(&mut records[pc], row);
        records[pc].mode = word;
        fused_records.push((pc, pc + 1));
    }
    fused_records
}

/// The fused record and its `mode` word of the pair at `pc`: a window pair's (`window_pair_record`), else a table
/// pair's settings (`pair_settings`); `None` where the pair stays unfused.
fn fused_pair_record(
    records: &[RecordDraft],
    install: &PairInstall<'_>,
    window_pairs: &[WindowPair],
    pairs: &[FusedPair],
    pc: usize,
) -> Option<(LaneRow, u64)> {
    let candidates = quench_runtime::staged::pair_candidates(
        install.decoded[pc].op(),
        install.decoded[pc + 1].op(),
    );
    if candidates == 0 {
        return None;
    }
    let (first, second) = (records[pc].kind(), records[pc + 1].kind());
    let window = candidates & WINDOW_PAIR_BITS != 0;
    let window = window.then(|| window_pair_record(window_pairs, first, second));
    window.flatten().or_else(|| {
        let pair = table_bits(candidates)
            .map(|index| &pairs[index])
            .find(|(a, b, _, _, _, _, _)| a(first) && b(second))?;
        pair_settings(records, install, pc, pair)
    })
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
    let &(_, _, backward, mode, numbers, number_b, fused) = pair;
    let (first, second) = (records[pc].kind(), records[pc + 1].kind());
    let direction = usize::from(backward(second));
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
    let (fused, immediate) = match equality_record(install.decoded, install.constants, pc, mode) {
        Some((row, word)) => ([row, row], word),
        None => (fused, 0),
    };
    let word = pair_word(mode, direction, immediate, dead_first, raw, out);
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
            && (plain_row::<{ quench_runtime::staged::MOVE_ROW }>(first)
                || plain_row::<{ quench_runtime::staged::WASM_I32_ADD_IMMEDIATE_ROW }>(first)))
}

/// The `mode` word of a fused pair record: its backward direction, its fixed-equality constant (`immediate`), and the
/// settings its table `mode` admits: `FUSED_DEAD_FIRST` skips `A`'s write where `dead_first`, `FUSED_RAW` keeps `A`'s
/// result raw where `raw`, and `out` is the raw-out bit of `B`. Each is clear where its table mode does not hold.
const fn pair_word(
    mode: u8,
    direction: usize,
    immediate: u64,
    dead_first: bool,
    raw: bool,
    out: bool,
) -> u64 {
    let mut word = (if direction == 1 {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    }) | immediate;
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
