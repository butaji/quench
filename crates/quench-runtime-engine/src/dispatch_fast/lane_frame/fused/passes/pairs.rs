//! The pair installs of the fused records: each pair of `staged::FUSED_ROWS` gets its record and its settings `mode`
//! (`fuse_rows`), and a fixed equality its own record (`equality_fusion`).

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

use super::raw::{jump_targets, raw_out_link};

/// The handler of `Binary` then the truth jump `jump` with the fixed equality `code` (`equality_fusion`).
fn equality_handler(jump: u16, code: u8) -> Option<Handler> {
    let table = quench_runtime::staged::EQUALITY_JUMP_ROWS
        .iter()
        .position(|row| *row == jump)?;
    Some(EQUALITY_JUMPS[table][usize::from(code) - 1])
}

/// The fixed equality of the pair `a` then `b` (`plain_equality`): a `Binary` `a` whose operator and right operand
/// are fixed here, then a truth jump `b`. Returns the `CMP` code (`equality_code`) and the record's `mode` word, which
/// holds an int32 right constant from `EQUALITY_IMMEDIATE_SHIFT`. `None` for any other pair, including a `Binary` a
/// flagged result or a left constant, which the generic pair keeps.
fn equality_fusion(
    a: quench_runtime::bytecode::WideInstruction,
    b: quench_runtime::bytecode::WideInstruction,
    constants: &[Value],
) -> Option<(u8, u64)> {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    if a.op() as u16 != quench_runtime::staged::BINARY_ROW
        || a.result_flags() != 0
        || !quench_runtime::staged::EQUALITY_JUMP_ROWS.contains(&(b.op() as u16))
    {
        return None;
    }
    let index = EQUALITY_OPERATORS
        .iter()
        .position(|operator| *operator == a.binary_operator())?;
    if a.operand_b().kind() != Some(Register) {
        return None;
    }
    let right = a.operand_c();
    let (form, word) = match right.kind()? {
        Register => (0, 0),
        Constant => match constants.get(usize::from(right.payload()))?.as_int() {
            Some(int) => (1, u64::from(int as u32) << EQUALITY_IMMEDIATE_SHIFT),
            None => (EQUALITY_CONSTANT_FORM, 0),
        },
        _ => return None,
    };
    Some((equality_code(index as u8, form), word))
}

// Pair `$pair`'s record handlers for its step family, indexed by the direction (`fused_row`). Its table
// mode is no instance: `fuse_rows` writes it as the record's settings bits, so one family instance serves
// every mode of the pair.
macro_rules! pairs {
    ($($pair:literal),*) => {
        [$((
            (|handler| plain_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }>(handler)) as fn(*const ()) -> bool,
            (|handler| plain_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }>(handler)) as fn(*const ()) -> bool,
            jump_row_backward::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }> as fn(*const ()) -> bool,
            quench_runtime::staged::FUSED_ROWS[fused_index($pair)].2,
            // Both rows are Number operators: a raw `A` result is then only a Number's operand.
            const { quench_runtime::staged::number_operator(LaneFields::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }>::OPCODE)
                && quench_runtime::staged::number_operator(LaneFields::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }>::OPCODE) },
            // `B` is a Number operator, so its result may be a raw-out (`MODE_RAW_OUT`) producer.
            const { quench_runtime::staged::number_operator(LaneFields::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }>::OPCODE) },
            [fused_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }, { quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }, { quench_runtime::staged::FUSED_PLAIN }>(false),
                fused_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }, { quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }, { quench_runtime::staged::FUSED_PLAIN }>(true)],
        )),*]
    };
}
// The window pairs: a pair whose first row is a window local's installs its window record
// (`FUSED_WINDOW`). The indices name `FUSED_ROWS` (its plain local-read and local-store pairs with a jump).
macro_rules! window_pairs {
    ($($pair:expr),*) => {
        [$((
            (|handler| is_window_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }>(handler)) as fn(*const ()) -> bool,
            (|handler| plain_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }>(handler)) as fn(*const ()) -> bool,
            jump_row_backward::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }> as fn(*const ()) -> bool,
            [fused_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }, { quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }, { quench_runtime::staged::FUSED_WINDOW }>(false),
                fused_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }, { quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }, { quench_runtime::staged::FUSED_WINDOW }>(true)],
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
fn window_pair_table() -> [WindowPair; 4] {
    window_pairs!(
        WINDOW_PAIRS[0],
        WINDOW_PAIRS[1],
        WINDOW_PAIRS[2],
        WINDOW_PAIRS[3]
    )
}

/// The fused pairs' install table: one entry per `FUSED_ROWS` index.  // AUDIT(TOD-2539 #59) open work order (do it, then delete this comment; never delete it unfixed): Size this table from the staged FUSED_ROWS length, not the literal 128, and build it from FUSED_ROWS only.
fn fused_pair_table() -> [FusedPair; 128] {
    const {
        assert!(
            quench_runtime::staged::FUSED_ROWS.len() <= 128,
            "`pairs!` covers 128 fused pairs; add indices"
        )
    };
    pairs!(
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47,
        48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70,
        71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93,
        94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112,
        113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127
    )
}

/// The fixed-equality record of the pair at `pc` and its `mode` word (`equality_fusion`, `equality_handler`), where the
/// plain pair admits one.
fn equality_record(
    decoded: &[quench_runtime::bytecode::WideInstruction],
    constants: &[Value],
    pc: usize,
    mode: u8,
) -> Option<(Handler, u64)> {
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
    first: *const (),
    second: *const (),
) -> Option<(Handler, u64)> {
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
/// liveness (`live`), whether it is an OSR loop, whether it has raw results, and its jump targets (`jump_targets`).
struct PairInstall<'a> {
    decoded: &'a [quench_runtime::bytecode::WideInstruction],
    constants: &'a [Value],
    live: Option<&'a quench_runtime::compile::liveness::RegisterMasks>,
    osr_loop: bool,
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
    records: &mut [LaneInstruction],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    constants: &[Value],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    osr_loop: bool,
    raw_results: bool,
) -> Vec<(usize, usize)> {
    let window_pairs = window_pair_table();
    let pairs = fused_pair_table();
    let install = PairInstall {
        decoded,
        constants,
        live,
        osr_loop,
        raw_results,
        targets: jump_targets(decoded, raw_results),
    };
    let mut fused_records = Vec::new();
    for pc in 0..records.len().saturating_sub(1) {
        let Some((handler, word)) = fused_pair_record(records, &install, &window_pairs, &pairs, pc)
        else {
            continue;
        };
        records[pc].handler = handler as *const ();
        records[pc].mode = word;
        fused_records.push((pc, pc + 1));
    }
    fused_records
}

/// The fused record and its `mode` word of the pair at `pc`: a window pair's (`window_pair_record`), else a table
/// pair's settings (`pair_settings`); `None` where the pair stays unfused.
fn fused_pair_record(
    records: &[LaneInstruction],
    install: &PairInstall<'_>,
    window_pairs: &[WindowPair],
    pairs: &[FusedPair],
    pc: usize,
) -> Option<(Handler, u64)> {
    let candidates = quench_runtime::staged::pair_candidates(
        install.decoded[pc].op(),
        install.decoded[pc + 1].op(),
    );
    if candidates == 0 {
        return None;
    }
    let (first, second) = (records[pc].handler, records[pc + 1].handler);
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

/// The fused record and its settings for the pair at `pc`, `pc + 1` with table entry `pair`, or `None` where the
/// pair stays unfused.
fn pair_settings(
    records: &[LaneInstruction],
    install: &PairInstall<'_>,
    pc: usize,
    pair: &FusedPair,
) -> Option<(Handler, u64)> {
    let &(_, _, backward, mode, numbers, number_b, fused) = pair;
    let (first, second) = (records[pc].handler, records[pc + 1].handler);
    let direction = usize::from(backward(second));
    if pair_stays_unfused(install.decoded, pc, first, direction, install.osr_loop) {
        return None;
    }
    // The dead-first form is only sound when `B` never reads `A`'s register, and nothing
    // after the pair reads it. `B`'s `a` is a read when `B` is a jump, so it counts as a read
    // here too; a value `B` that overwrites `a` is simply not claimed dead (conservative).
    // A jump `B`'s target is not checked, so `FUSED_DEAD_FIRST` names value rows only.
    let dead_first = dead_first_pair(records, install.live, pc);
    // A `FUSED_RAW` pair keeps `A`'s double result raw only where both rows are Number operators
    // (`numbers`), `B` reads `A`'s register as an operand, and nothing after the pair reads it
    // (`B` may write it instead). Its raw bits are then only ever a Number operand. A function with
    // a handler never does (`raw_results`): a catch may read any register.
    let raw = install.raw_results
        && mode == quench_runtime::staged::FUSED_RAW
        && numbers
        && raw_pair_reads(records, install.live, pc);
    // `B`'s raw-out: its double result feeds the next record as a raw Number (`raw_out_link`).
    let out = install.raw_results
        && number_b
        && raw_out_link(records, install.live, install.targets.as_ref(), pc + 1);
    // A `Binary` equality then a truth jump takes its fixed-equality record and the int32 constant in `mode` (`equality_fusion`).
    let (fused, immediate) = match equality_record(install.decoded, install.constants, pc, mode) {
        Some((handler, word)) => ([handler, handler], word),
        None => (fused, 0),
    };
    let word = pair_word(mode, direction, immediate, dead_first, raw, out);
    Some((fused[direction], word))
}

/// Whether the pair at `pc` stays unfused, given its first record `first` and its second's `direction`: an arithmetic
/// `Binary`, which runs its own operator row (`specialize_plain_operators`), whose operator is a parameter of the
/// instantiation (a pair would decode and dispatch on it at run time instead); or a move or an add of a constant at a
/// hot OSR latch, which stays its own record, as `install_loop_sites` reads the latch (`derive_lane_view`'s `then_fuses`).
fn pair_stays_unfused(
    decoded: &[quench_runtime::bytecode::WideInstruction],
    pc: usize,
    first: *const (),
    direction: usize,
    osr_loop: bool,
) -> bool {
    [pc, pc + 1]
        .into_iter()
        .any(|at| super::super::super::arithmetic_binary(decoded[at]))
        || (osr_loop
            && direction == 1
            && (plain_row::<{ quench_runtime::staged::MOVE_ROW }>(first)
                || plain_row::<{ quench_runtime::staged::WASM_I32_ADD_IMMEDIATE_ROW }>(first)))
}

/// The `mode` word of a fused pair record: its backward direction, its fixed-equality constant (`immediate`), and the
/// settings its table `mode` admits: `FUSED_DEAD_FIRST` skips `A`'s write where `dead_first`, `FUSED_RAW` keeps `A`'s
/// result raw where `raw`, and `out` is the raw-out bit of `B`. Each is clear where its table mode does not hold.
fn pair_word(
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
    records: &[LaneInstruction],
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
    records: &[LaneInstruction],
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
