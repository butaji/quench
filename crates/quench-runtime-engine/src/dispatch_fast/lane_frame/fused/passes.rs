//! The install passes of the fused records: `fuse_chains` gives each chain its record and `fuse_rows`
//! each pair its record and settings (`mode`). Both are plain functions run once per function at install,
//! so the per-bytecode handlers they install (`fused.rs`) stay in their own codegen units.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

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

/// Whether the double result of the producer at `producer` keeps its raw bits (a chain's raw link):
/// the next record reads that register as an operand, and the register is dead after the next record
/// or the next record writes it. A keyed element access (`keyed`) reads it as its key alone, so its
/// base and a store's value must not name the register. Liveness is asked only where the link shape holds.
fn chain_link_raw(
    records: &[LaneInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    producer: usize,
    keyed: bool,
) -> bool {
    let (first, second) = (&records[producer], &records[producer + 1]);
    let names = |field: u16| Operand(field).register_index() == Some(first.a);
    let dead_after = || {
        live.and_then(|masks| masks.get(producer + AFTER_PAIR))
            .is_some_and(|after| {
                quench_runtime::compile::liveness::register_dead(after, usize::from(first.a))
            })
    };
    if keyed {
        names(second.c) && !names(second.b) && second.a != first.a && dead_after()
    } else {
        (names(second.b) || names(second.c)) && (second.a == first.a || dead_after())
    }
}

/// Records a raw result may pass over between its producer and its consumer (`raw_out_link`): the
/// plain increment and element read rows (`plain_row`), at any flag. Neither jumps nor calls, and a
/// jump row or a call row never matches these two opcodes' plain rows.
fn passed_row(handler: *const ()) -> bool {
    plain_row::<{ quench_runtime::staged::INC_DEC_ROW }>(handler)
        || plain_row::<{ quench_runtime::staged::ELEMENT_READ_ROW }>(handler)
}

/// The jump targets of a function's decoded instructions, or `None` where one cannot be named: a Wasm
/// branch table's entries are not its immediate, so no record between two others is then known to be
/// unentered. A `JumpTarget` immediate names its target.
fn jump_targets(
    decoded: &[quench_runtime::bytecode::WideInstruction],
) -> Option<quench_runtime::bitset::BitSet> {
    let mut targets = quench_runtime::bitset::BitSet::new(decoded.len());
    for instruction in decoded {
        let op = instruction.op();
        if quench_runtime::staged::wasm_branch_table(op) {
            return None;
        }
        if !op.control_flow_layout().jumps() {
            continue;
        }
        if op.immediate_role() != quench_runtime::bytecode::ImmediateRole::JumpTarget {
            return None;
        }
        let target = usize::try_from(instruction.jump_target()).ok()?;
        if target >= decoded.len() {
            return None;
        }
        targets.insert(target);
    }
    Some(targets)
}

/// How many records `raw_out_link` passes over at most, past the producer's next record.
const RAW_PASS: usize = 6;

/// Whether a fused record's last link `producer` keeps its double result raw (`MODE_RAW_OUT`):
/// the first record after it that names the producer's register is a Number binary row (`number_binary_row`)
/// that reads the register as an operand, and the register is dead after that record or that record writes it.
/// The records between them name neither the register nor anything else that could read it: each is a
/// `passed_row`, not a jump target (`targets`, from `jump_targets`), and none is a jump or a call. Its raw
/// bits are then only ever read as the Number operand of that row, which reads a raw double as a Number
/// (`number_operand`). `targets` is `None` where the function's jump targets are unknown: no record passes.
fn raw_out_link(
    records: &[LaneInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    targets: Option<&quench_runtime::bitset::BitSet>,
    producer: usize,
) -> bool {
    let Some(targets) = targets else { return false };
    let register = records[producer].a;
    let Some(consumer) = raw_pass_consumer(records, targets, register, producer) else {
        return false;
    };
    let next = &records[consumer];
    let reads = [next.b, next.c]
        .into_iter()
        .any(|field| Operand(field).register_index() == Some(register));
    reads
        && number_binary_row(next.handler)
        && (next.a == register
            || live
                .and_then(|masks| masks.get(consumer + 1))
                .is_some_and(|after| {
                    quench_runtime::compile::liveness::register_dead(after, usize::from(register))
                }))
}

/// The first record after `producer` that names `register`, past only `passed_row`s that are no jump target
/// (`targets`) within `RAW_PASS` records; `None` where a record in between cannot be passed.
fn raw_pass_consumer(
    records: &[LaneInstruction],
    targets: &quench_runtime::bitset::BitSet,
    register: u16,
    producer: usize,
) -> Option<usize> {
    let names = |field: u16| field == register || Operand(field).register_index() == Some(register);
    let names_record =
        |record: &LaneInstruction| names(record.a) || names(record.b) || names(record.c);
    let mut consumer = producer + 1;
    loop {
        let record = records.get(consumer)?;
        if names_record(record) {
            return Some(consumer);
        }
        if consumer - producer > RAW_PASS
            || !passed_row(record.handler)
            || targets.contains(consumer)
        {
            return None;
        }
        consumer += 1;
    }
}

/// Whether `handler` is a plain Number binary row (`staged::BINARY_ROW`, `NUMERIC_ADD_ROW`, `NUMERIC_MULTIPLY_ROW`):
/// the rows a raw result may feed (`raw_out_link`).
fn number_binary_row(handler: *const ()) -> bool {
    plain_row::<{ quench_runtime::staged::BINARY_ROW }>(handler)
        || plain_row::<{ quench_runtime::staged::NUMERIC_ADD_ROW }>(handler)
        || plain_row::<{ quench_runtime::staged::NUMERIC_MULTIPLY_ROW }>(handler)
}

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
    // The jump targets a raw result may not pass over (`raw_out_link`); a function with a handler has no raw results.
    let targets = if raw_results {
        jump_targets(decoded)
    } else {
        None
    };
    let window_chains = window_chain_table();
    let chains = plain_chain_table();
    let mut fused_records = Vec::new();
    for pc in 0..records.len() {
        let Some((_, length, handler, eligible, keyed, last_row)) = chains
            .iter()
            .chain(window_chains.iter())
            .find(|(links, length, _, _, _, _)| {
                pc + length <= records.len()
                    && (0..*length).all(|k| links[k](records[pc + k].handler))
            })
        else {
            continue;
        };
        let (length, eligible, keyed) = (*length, *eligible, *keyed);
        // The raw mask: each eligible link whose producer's register the next record takes raw.
        let raw = if raw_results {
            chain_raw_mask(records, live, targets.as_ref(), pc, length, eligible, keyed)
        } else {
            0
        };
        // A chain whose last link is a jump takes its direction from that record's distance (`MODE_BACKWARD`).
        let backward = if jumps_by_row(quench_runtime::staged::row_op(*last_row))
            && records[pc + length - 1].jump() <= 0
        {
            quench_runtime::staged::MODE_BACKWARD
        } else {
            0
        };
        records[pc].handler = *handler as *const ();
        records[pc].mode = quench_runtime::staged::raw_mask_word(raw as u8) | backward;
        fused_records.push((pc, pc + length - 1));
    }
    fused_records
}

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
    ($($pair:literal),*) => {
        [$((
            (|handler| is_window_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }>(handler)) as fn(*const ()) -> bool,
            (|handler| plain_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }>(handler)) as fn(*const ()) -> bool,
            jump_row_backward::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }> as fn(*const ()) -> bool,
            [fused_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }, { quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }, { quench_runtime::staged::FUSED_WINDOW }>(false),
                fused_row::<{ quench_runtime::staged::FUSED_ROWS[fused_index($pair)].0 }, { quench_runtime::staged::FUSED_ROWS[fused_index($pair)].1 }, { quench_runtime::staged::FUSED_WINDOW }>(true)],
        )),*]
    };
}

/// The window pairs' install table (`window_pairs!`).
fn window_pair_table() -> [WindowPair; 4] {
    window_pairs!(31, 34, 35, 63)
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
    // The jump targets a raw-out record may not pass over (`raw_out_link`).
    let targets = if raw_results {
        jump_targets(decoded)
    } else {
        None
    };
    let mut fused_records = Vec::new();
    for pc in 0..records.len().saturating_sub(1) {
        let (first, second) = (records[pc].handler, records[pc + 1].handler);
        if let Some((_, _, backward, window)) = window_pairs
            .iter()
            .find(|(a, b, _, _)| a(first) && b(second))
        {
            let direction = usize::from(backward(second));
            records[pc].handler = window[direction] as *const ();
            records[pc].mode = if direction == 1 {
                quench_runtime::staged::MODE_BACKWARD
            } else {
                0
            };
            fused_records.push((pc, pc + 1));
            continue;
        }
        let Some(pair) = pairs
            .iter()
            .find(|(a, b, _, _, _, _, _)| a(first) && b(second))
        else {
            continue;
        };
        if let Some((handler, word)) = pair_settings(
            records,
            decoded,
            constants,
            live,
            osr_loop,
            raw_results,
            targets.as_ref(),
            pc,
            pair,
        ) {
            records[pc].handler = handler as *const ();
            records[pc].mode = word;
            fused_records.push((pc, pc + 1));
        }
    }
    fused_records
}

/// The fused record and its settings for the pair at `pc`, `pc + 1` with table entry `pair`, or `None` where the
/// pair stays unfused.
fn pair_settings(
    records: &[LaneInstruction],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    constants: &[Value],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    osr_loop: bool,
    raw_results: bool,
    targets: Option<&quench_runtime::bitset::BitSet>,
    pc: usize,
    pair: &FusedPair,
) -> Option<(Handler, u64)> {
    let &(_, _, backward, mode, numbers, number_b, fused) = pair;
    let (first, second) = (records[pc].handler, records[pc + 1].handler);
    // An arithmetic `Binary` runs its own operator row (`specialize_plain_operators`), whose operator is a
    // parameter of the instantiation: a pair would decode and dispatch on it at run time instead.
    if [pc, pc + 1]
        .into_iter()
        .any(|at| super::super::arithmetic_binary(decoded[at]))
    {
        return None;
    }
    let direction = usize::from(backward(second));
    // A move or an add of a constant at a hot OSR latch stays its own record, which
    // `install_loop_sites` read as the latch's (`derive_lane_view`'s `then_fuses`).
    if osr_loop
        && direction == 1
        && (plain_row::<{ quench_runtime::staged::MOVE_ROW }>(first)
            || plain_row::<{ quench_runtime::staged::WASM_I32_ADD_IMMEDIATE_ROW }>(first))
    {
        return None;
    }
    // The dead-first form is only sound when `B` never reads `A`'s register, and nothing
    // after the pair reads it. `B`'s `a` is a read when `B` is a jump, so it counts as a read
    // here too; a value `B` that overwrites `a` is simply not claimed dead (conservative).
    // A jump `B`'s target is not checked, so `FUSED_DEAD_FIRST` names value rows only.
    let dead_first = dead_first_pair(records, live, pc);
    // A `FUSED_RAW` pair keeps `A`'s double result raw only where both rows are Number operators
    // (`numbers`), `B` reads `A`'s register as an operand, and nothing after the pair reads it
    // (`B` may write it instead). Its raw bits are then only ever a Number operand. A function with
    // a handler never does (`raw_results`): a catch may read any register.
    let raw = raw_results
        && mode == quench_runtime::staged::FUSED_RAW
        && numbers
        && raw_pair_reads(records, live, pc);
    // `B`'s raw-out: its double result feeds the next record as a raw Number (`raw_out_link`).
    let out = raw_results && number_b && raw_out_link(records, live, targets, pc + 1);
    // The record's settings: a `FUSED_DEAD_FIRST` pair skips `A`'s write only where liveness proves it
    // (`dead_first`), a `FUSED_RAW` pair keeps `A`'s result raw only where `raw` holds, and `B`'s raw-out
    // bit is `out`. Each is clear where its table mode does not hold, which is the staged pair without it.
    // A `Binary` equality then a truth jump takes its fixed-equality record and the int32 constant in `mode` (`equality_fusion`).
    let equality = if mode == quench_runtime::staged::FUSED_PLAIN {
        equality_fusion(decoded[pc], decoded[pc + 1], constants)
    } else {
        None
    }
    .and_then(|(code, word)| Some((equality_handler(decoded[pc + 1].op() as u16, code)?, word)));
    let (fused, immediate) = match equality {
        Some((handler, word)) => ([handler, handler], word),
        None => (fused, 0),
    };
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
    Some((fused[direction], word))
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
