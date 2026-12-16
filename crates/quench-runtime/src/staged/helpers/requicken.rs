//! `requicken`: the chain's record rewrite (`=> requicken ROW`), one staged family with a body per
//! stage. The interpreter switches the lane record (`vm::rewrite::live`). A compiled stage never rewrites
//! words: its body leaves through its miss edge, and the interpreter performs the switch on the way back.
//! A stage that rewrites names its `Record` and chooses its body; there is no default body.
//!
//! The interpreter's switch is data: the facts of the record and of the row it takes select an `Outcome`
//! from `CASES`, first match wins.

use crate::bytecode::REGISTER_MASK;
use crate::staged::{ Concrete};
use crate::vm::engine_types::{
    ACC_B, ACC_C, ACC_NONE, Ip, LaneRow, RowKind, loop_header_site, record_row,
};
use crate::vm::rewrite::{self, Switch, UNCONDITIONAL, Widen};

pub use super::requicken_trait::Requicken;

/// The flag a two-operand arithmetic record (`Binary`, `NumericAdd`) carries when its `a` names a numeric
/// local target's frame slot: the row computes into that register and moves the value to the slot.
pub const FLAG_LOCAL_RESULT: u8 = 21;

/// A lane record: the first record of the view holding it, the record, and the rows the switch takes from the
/// lane: the general step and the `this`-trusted pairs `(plain, trusted)`, none while the lane does not trust `this`.
#[derive(Clone, Copy)]
pub struct LaneRecord {
    base: Ip,
    ip: Ip,
    general: LaneRow,
    trusted: &'static [(LaneRow, LaneRow)],
}

impl LaneRecord {
    /// # Safety
    /// `base` is the first record of the view holding `ip`, and `ip` is a record of it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn new(
        base: Ip,
        ip: Ip,
        general: LaneRow,
        trusted: &'static [(LaneRow, LaneRow)],
    ) -> Self {
        Self { base, ip, general, trusted }
    }
}

impl<Bases: Copy> Requicken for Concrete<Bases> {
    type Record = LaneRecord;
    type Row = LaneRow;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn requicken<A: Copy>(&mut self, record: LaneRecord, to: LaneRow, _assumed: A, _miss: ()) -> Option<()> {
        // SAFETY: the `LaneRecord` contract, which the lane that built `record` holds.
        unsafe { switch(record, to) };
        Some(())
    }
}

/// What a switch does: the body the interpreter runs for each case.
#[derive(Clone, Copy)]
enum Outcome {
    /// The record keeps `loop_header_miss`; its loop site holds the row.
    HoldAtSite,
    /// The record is a general step whose operand carries flags: it stays on its general step.
    Keep,
    /// A numeric local target's row gives way to a row that is not one: the record widens to its general step.
    WidenToGeneral,
    /// The row the record takes, in its trusted form while the lane trusts `this`.
    Plain,
}

/// The facts of a switch, one bit each, which `CASES` matches.
const LOOP_HEADER: u8 = 1 << 0;
const FLAGGED_GENERAL: u8 = 1 << 1;
const LOCAL_FROM: u8 = 1 << 2;
const LOCAL_TO: u8 = 1 << 3;

/// The switch's cases as (facts mask, facts value, outcome). The last case matches every switch.
const CASES: [(u8, u8, Outcome); 4] = [
    (LOOP_HEADER, LOOP_HEADER, Outcome::HoldAtSite),
    (FLAGGED_GENERAL, FLAGGED_GENERAL, Outcome::Keep),
    (LOCAL_FROM | LOCAL_TO, LOCAL_FROM, Outcome::WidenToGeneral),
    (0, 0, Outcome::Plain),
];

/// The kinds of the rows `lane_row!` names by path: `loop_header_miss` and `general_step_in_lane`.
const LOOP_HEADER_KIND: RowKind = RowKind::of_path("loop_header_miss", &[]);
const GENERAL_KIND: RowKind = RowKind::of_path("general_step_in_lane", &[]);

/// The kind of a numeric local target's row: `generated_row` at operator `op` and accumulator `acc`, with
/// `FLAG_LOCAL_RESULT`.
const fn local_kind(op: u16, acc: u8) -> RowKind {
    RowKind::of("generated_row", &[op as u64, acc as u64, FLAG_LOCAL_RESULT as u64])
}

/// The kinds of the numeric local target's rows: `Binary` and `NumericAdd` at each accumulator field.
const LOCAL_KINDS: [RowKind; 6] = [
    local_kind(crate::bytecode::index::BINARY, ACC_NONE),
    local_kind(crate::bytecode::index::BINARY, ACC_B),
    local_kind(crate::bytecode::index::BINARY, ACC_C),
    local_kind(crate::bytecode::index::NUMERIC_ADD, ACC_NONE),
    local_kind(crate::bytecode::index::NUMERIC_ADD, ACC_B),
    local_kind(crate::bytecode::index::NUMERIC_ADD, ACC_C),
];

/// The facts of a switch of `record`, whose current row has kind `current`, to a row of kind `to`.
///
/// # Safety
/// `record.ip` is a live record of its view.
unsafe fn facts(record: LaneRecord, current: RowKind, to: RowKind) -> u8 {
    // SAFETY: the function's contract.
    let flagged = current == GENERAL_KIND && unsafe { (*record.ip).a } & !REGISTER_MASK != 0;
    (u8::from(current == LOOP_HEADER_KIND) * LOOP_HEADER)
        | (u8::from(flagged) * FLAGGED_GENERAL)
        | (u8::from(LOCAL_KINDS.contains(&current)) * LOCAL_FROM)
        | (u8::from(LOCAL_KINDS.contains(&to)) * LOCAL_TO)
}

/// The number of fact patterns a switch can hold: one per combination of the fact bits.
const FACT_PATTERNS: usize = 1 << 4;

/// The outcome of every fact pattern: the first case whose mask and value the pattern matches,
/// indexed by the pattern, so a switch reads its outcome in one load.
const OUTCOMES: [Outcome; FACT_PATTERNS] = outcome_table();

const fn outcome_table() -> [Outcome; FACT_PATTERNS] {
    let mut table = [Outcome::Plain; FACT_PATTERNS];
    let mut pattern = 0;
    while pattern < FACT_PATTERNS {
        let mut case = 0;
        while case < CASES.len() {
            let (mask, value, outcome) = CASES[case];
            if pattern as u8 & mask == value {
                table[pattern] = outcome;
                break;
            }
            case += 1;
        }
        pattern += 1;
    }
    table
}

/// The outcome of the first case whose mask and value the facts `facts` match (`OUTCOMES`).
fn outcome(facts: u8) -> Outcome {
    OUTCOMES[usize::from(facts)]
}

/// The trusted form of `row` among `trusted`, or `row` when the lane has none for it.
fn trusted_form(row: LaneRow, trusted: &[(LaneRow, LaneRow)]) -> LaneRow {
    trusted
        .iter()
        .find(|(plain, _)| plain.kind() == row.kind())
        .map_or(row, |(_, form)| *form)
}

/// The switch of a lane record: its facts pick the outcome, and the outcome writes the record or its loop site.
///
/// # Safety
/// `record` is a `LaneRecord`: `base` holds `ip`, and no reference to the record's handler is live.
unsafe fn switch(record: LaneRecord, to: LaneRow) {
    // SAFETY: the function's contract.
    unsafe {
        let current = record_row(record.base, record.ip).kind();
        match outcome(facts(record, current, to.kind())) {
            Outcome::HoldAtSite => {
                rewrite::loop_header::<Switch>(&*loop_header_site(record.ip), to, UNCONDITIONAL)
            }
            Outcome::Keep => {}
            Outcome::WidenToGeneral => {
                rewrite::live::<Widen>(record.base, record.ip, record.general, UNCONDITIONAL)
            }
            Outcome::Plain => {
                rewrite::live::<Switch>(record.base, record.ip, trusted_form(to, record.trusted), UNCONDITIONAL)
            }
        }
    }
}
