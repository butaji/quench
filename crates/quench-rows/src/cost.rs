//! Cost semantics: a row's cost in exact instructions (Ir), calibrated against the cost table. Cost adds along
//! composition, so the cheapest plan is an argmin over sums.

use core::ops::Add;

/// Instructions retired (exact Ir).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cost {
    pub ir: u64,
}

impl Cost {
    pub const ZERO: Cost = Cost { ir: 0 };
    pub const fn ir(ir: u64) -> Self {
        Self { ir }
    }
    /// `self` run `times` times (a kernel body over its trip count).
    pub const fn times(self, times: u64) -> Self {
        Self {
            ir: self.ir.saturating_mul(times),
        }
    }
}

impl Add for Cost {
    type Output = Cost;
    fn add(self, other: Cost) -> Cost {
        Cost {
            ir: self.ir.saturating_add(other.ir),
        }
    }
}

/// One bench's measured cost per tier, in the order the tiers are written: a lower tier costs more.
#[derive(Clone, Copy, Debug)]
pub struct Measured {
    pub bench: &'static str,
    pub interp: Cost,
    pub bjit: Cost,
    pub ujit: Cost,
    pub aot: Option<Cost>,
    pub default: Cost,
}

/// The tier order holds for one bench: no-jit >= b-jit >= u-jit >= aot, and default is the cheapest of them.
pub const fn order_holds(m: &Measured) -> bool {
    let (interp, bjit, ujit, default) = (m.interp.ir, m.bjit.ir, m.ujit.ir, m.default.ir);
    let aot_holds = match m.aot {
        Some(aot) => aot.ir <= ujit,
        None => true,
    };
    bjit <= interp
        && ujit <= bjit
        && aot_holds
        && default <= interp
        && default <= bjit
        && default <= ujit
}

/// What a `CostTable` value prices. Per-bytecode kinds are the work one bytecode of a lane body
/// costs in the tier that runs it; the rest are entries, compiles, plans and speculated reads. The
/// meaning of each row is in `cost_table.txt`. `ExitReplay` is the last kind: `CostKind::COUNT`
/// follows from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostKind {
    /// One bytecode run by the interpreter.
    InterpPerBytecode,
    /// One bytecode run by the b-jit stencil body.
    BasePerBytecode,
    /// One bytecode run by the Cranelift body the AOT image shares with the u-jit.
    AheadPerBytecode,
    /// One bytecode run by a u-jit body compiled without the mid-end (`CompileLevel::Quick`).
    QuickPerBytecode,
    /// Entering a lane body: the one entry driver's crossing, the same for every body tier.
    BodyEntry,
    /// Entering a loop region from the lane.
    RegionEntry,
    /// The code generator's time per IR instruction.
    CompilePerIr,
    /// The per-mille share of a compile's time that waits on the running program when a second core
    /// runs the code generator's thread. A share, not Ir: the one row a `CostTable` holds per mille.
    CompileWallShare,
    /// The plan of a lane body per IR instruction, on the program's own thread.
    PlanPerIr,
    /// One speculated read's guard when its fact holds: a load and a compare.
    GuardRead,
    /// The in-place generic read through the VM cache's hit path (`field_probe`), either way.
    ProbeRead,
    /// A speculation's leave: the replayed instructions, on top of `RegionEntry`.
    ExitReplay,
}

impl CostKind {
    /// The number of kinds, one value each in a `CostTable`.
    pub const COUNT: usize = Self::ExitReplay as usize + 1;
}

/// Each kind's name in `cost_table.txt`: the enum's variant name.
const KIND_NAMES: [(&str, CostKind); CostKind::COUNT] = [
    ("InterpPerBytecode", CostKind::InterpPerBytecode),
    ("BasePerBytecode", CostKind::BasePerBytecode),
    ("AheadPerBytecode", CostKind::AheadPerBytecode),
    ("QuickPerBytecode", CostKind::QuickPerBytecode),
    ("BodyEntry", CostKind::BodyEntry),
    ("RegionEntry", CostKind::RegionEntry),
    ("CompilePerIr", CostKind::CompilePerIr),
    ("CompileWallShare", CostKind::CompileWallShare),
    ("PlanPerIr", CostKind::PlanPerIr),
    ("GuardRead", CostKind::GuardRead),
    ("ProbeRead", CostKind::ProbeRead),
    ("ExitReplay", CostKind::ExitReplay),
];

/// One value per `CostKind`: the costs the tier models read. A table is data: a recalibration edits
/// `cost_table.txt`, and the models read it by kind, never by a constant of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostTable {
    values: [u64; CostKind::COUNT],
}

impl CostTable {
    /// The table of `text`: one `Kind value` line per kind, with `#` comments and blank lines
    /// skipped. Every kind must have exactly one line. A const parser, so `CALIBRATED` is built at
    /// compile time.
    pub const fn parse(text: &[u8]) -> Self {
        let mut values = [0; CostKind::COUNT];
        let mut seen = [false; CostKind::COUNT];
        let mut start = 0;
        while start < text.len() {
            let end = line_end(text, start);
            if let Some((kind, value)) = parse_line(text, start, end) {
                let slot = kind as usize;
                assert!(!seen[slot], "each cost kind is one row");
                seen[slot] = true;
                values[slot] = value;
            }
            start = end + 1;
        }
        let mut slot = 0;
        while slot < CostKind::COUNT {
            assert!(seen[slot], "one row per cost kind");
            slot += 1;
        }
        Self { values }
    }

    /// The value of `kind`.
    pub const fn get(&self, kind: CostKind) -> u64 {
        self.values[kind as usize]
    }

    /// `self` with `kind` set to `value`: a test's variant of a table.
    pub const fn with(mut self, kind: CostKind, value: u64) -> Self {
        self.values[kind as usize] = value;
        self
    }
}

/// The calibrated costs, in Ir (`CompileWallShare` a per-mille share), parsed at compile time from
/// `cost_table.txt`, which documents each row and its seed.
pub const CALIBRATED: CostTable = CostTable::parse(include_str!("cost_table.txt").as_bytes());

const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r')
}

/// The index of the newline ending the line that starts at `at`, or the text's length.
const fn line_end(text: &[u8], mut at: usize) -> usize {
    while at < text.len() && text[at] != b'\n' {
        at += 1;
    }
    at
}

/// The first index at or after `at`, before `end`, that is not a blank.
const fn skip_blank(text: &[u8], mut at: usize, end: usize) -> usize {
    while at < end && is_blank(text[at]) {
        at += 1;
    }
    at
}

/// The first index at or after `at`, before `end`, that is a blank (or `end`).
const fn skip_word(text: &[u8], mut at: usize, end: usize) -> usize {
    while at < end && !is_blank(text[at]) {
        at += 1;
    }
    at
}

/// The kind and value of the line `text[start..end]`, or `None` for a comment or a blank line.
const fn parse_line(text: &[u8], start: usize, end: usize) -> Option<(CostKind, u64)> {
    let name_start = skip_blank(text, start, end);
    if name_start == end || text[name_start] == b'#' {
        return None;
    }
    let name_end = skip_word(text, name_start, end);
    let value_start = skip_blank(text, name_end, end);
    let value_end = skip_word(text, value_start, end);
    let kind = kind_named(text, name_start, name_end);
    Some((kind, parse_number(text, value_start, value_end)))
}

/// The kind whose name is `text[start..end]`.
const fn kind_named(text: &[u8], start: usize, end: usize) -> CostKind {
    let mut i = 0;
    while i < KIND_NAMES.len() {
        if bytes_eq(text, start, end, KIND_NAMES[i].0.as_bytes()) {
            return KIND_NAMES[i].1;
        }
        i += 1;
    }
    panic!("unknown cost kind in cost_table.txt")
}

/// Whether `text[start..end]` is the bytes of `name`.
const fn bytes_eq(text: &[u8], start: usize, end: usize, name: &[u8]) -> bool {
    if end - start != name.len() {
        return false;
    }
    let mut i = 0;
    while i < name.len() {
        if text[start + i] != name[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The decimal value of `text[start..end]`, which must be one or more digits.
const fn parse_number(text: &[u8], start: usize, end: usize) -> u64 {
    assert!(start < end, "each kind has a value");
    let mut value = 0;
    let mut at = start;
    while at < end {
        let digit = text[at];
        assert!(digit.is_ascii_digit(), "a value is decimal digits");
        value = value * 10 + (digit - b'0') as u64;
        at += 1;
    }
    value
}

/// One tier's predicted cost of running a body, in Ir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierCost {
    pub tier: crate::projection::Tier,
    /// Predicted cost of one execution's work in the tier.
    pub per_run: u64,
    /// Cost each execution pays to enter the tier's body.
    pub entry: u64,
    /// One-time cost of making the tier's code.
    pub compile: u64,
    /// Predicted executions the cost is spread over.
    pub runs: u64,
}

impl TierCost {
    /// The whole cost over the predicted runs: the compile, then each run's entry and work.
    pub const fn total(self) -> u64 {
        self.compile.saturating_add(
            self.runs
                .saturating_mul(self.entry.saturating_add(self.per_run)),
        )
    }
}

/// The tier that runs the body cheapest: the least `TierCost::total`. A tie goes to the earlier
/// entry, so `costs` lists the lower tier first (no-jit, b-jit, u-jit, aot). An empty `costs` picks the
/// interpreter, which needs no compile and no entry.
pub fn pick(costs: &[TierCost]) -> crate::projection::Tier {
    costs
        .iter()
        .enumerate()
        .min_by_key(|(order, cost)| (cost.total(), *order))
        .map_or(crate::projection::Tier::Interp, |(_, cost)| cost.tier)
}

/// The index of the first bench that breaks the tier order, if any.
pub const fn first_violation(table: &[Measured]) -> Option<usize> {
    let mut i = 0;
    while i < table.len() {
        if !order_holds(&table[i]) {
            return Some(i);
        }
        i += 1;
    }
    None
}
