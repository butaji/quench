//! Cost semantics: a row's cost in exact instructions (Ir), calibrated against the cost table. Cost adds along
//! composition, so the cheapest plan is an argmin over sums.

use crate::depth::{Depth, DepthCap};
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
/// meaning of each row is in `cost_table.txt`. `BytesPerOpFull` is the last kind: `CostKind::COUNT`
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
    /// The compile of one op into stencil code (`Depth::Stencil`): the plan's share, no code generator.
    CompilePerOpStencil,
    /// The compile of one op into Cranelift code (`Depth::Full`): IR per op times `CompilePerIr`.
    CompilePerOpFull,
    /// The resident bytes one op's stencil code takes (`Depth::Stencil`).
    BytesPerOpStencil,
    /// The resident bytes one op's Cranelift code takes (`Depth::Full`).
    BytesPerOpFull,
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
    ("CompilePerOpStencil", CostKind::CompilePerOpStencil),
    ("CompilePerOpFull", CostKind::CompilePerOpFull),
    ("BytesPerOpStencil", CostKind::BytesPerOpStencil),
    ("BytesPerOpFull", CostKind::BytesPerOpFull),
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

/// Parts per thousand: the unit of `CompileWallShare`, of `Prices::p_permille` and of the prices' scales.
pub const PER_MILLE: u64 = 1000;

/// The online prices the promotion rule reads (`threshold`). Each is a scaled integer: `lambda_milli` is
/// λ = T/M in Ir per resident byte, times 1000; `mu_milli` is μ = T/S, times 1000; `p_permille` is the
/// chance a fact is invalidated after warm-up, times 1000. The process measures them (`vm::cost_facts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prices {
    pub lambda_milli: u64,
    pub mu_milli: u64,
    pub p_permille: u64,
}

/// The executed Ir per op at each depth, `e_d`, by depth index (`Zero`, `Stencil`, `Full`). `Closed` runs at
/// `Full`'s rate: no promotion leaves it, and the closed world is priced as the open one until it is measured.
const EXEC_KINDS: [CostKind; 3] = [
    CostKind::InterpPerBytecode,
    CostKind::BasePerBytecode,
    CostKind::AheadPerBytecode,
];

/// The rows a promotion into `to` pays per op: its compile (`c`) and its resident bytes (`m`).
const fn promotion_kinds(to: Depth) -> (CostKind, CostKind) {
    match to {
        Depth::Stencil => (CostKind::CompilePerOpStencil, CostKind::BytesPerOpStencil),
        Depth::Zero | Depth::Full | Depth::Closed => {
            (CostKind::CompilePerOpFull, CostKind::BytesPerOpFull)
        }
    }
}

/// `e_d`: the executed Ir per op at `depth`.
fn exec_per_op(table: &CostTable, depth: Depth) -> u64 {
    let index = (depth as usize).min(EXEC_KINDS.len() - 1);
    table.get(EXEC_KINDS[index])
}

/// The runs after which promoting one op from `from` to `to` pays (deterministic ski rental, 2-competitive):
/// `R*_{from->to} = ((1+p) c_to + lambda m_to) / (e_from - e_to)`, with `c_to` the compile share
/// (`CompileWallShare` of `c_to`), in exact integer arithmetic rounded up. `0` where `to` is not deeper,
/// `u64::MAX` where the promotion saves nothing per run.
pub fn threshold(table: &CostTable, prices: &Prices, from: Depth, to: Depth) -> u64 {
    if to <= from {
        return 0;
    }
    let saved = exec_per_op(table, from).saturating_sub(exec_per_op(table, to));
    if saved == 0 {
        return u64::MAX;
    }
    let (compile, bytes) = promotion_kinds(to);
    // Scaled by PER_MILLE^2: the compile's (1+p) and wall share, and lambda's per-mille scale.
    let compile_ir = u128::from(table.get(compile)) * u128::from(table.get(CostKind::CompileWallShare));
    let outlay = u128::from(PER_MILLE + prices.p_permille) * compile_ir
        + u128::from(PER_MILLE) * u128::from(prices.lambda_milli) * u128::from(table.get(bytes));
    let per_run = u128::from(PER_MILLE) * u128::from(PER_MILLE) * u128::from(saved);
    u64::try_from(outlay.div_ceil(per_run)).unwrap_or(u64::MAX)
}

/// Depth `from` may skip: a promotion to `Stencil` from `Zero` is skipped when `R*_{0->1} >= R*_{0->2} / 2`
/// (`2 R*_{0->1} >= R*_{0->2}`) and `Full` is allowed, so the function goes straight to full facts.
const SKIP_FACTOR: u64 = 2;

/// Whether the promotion of `from` to `Stencil` is skipped under `cap`: see `SKIP_FACTOR`.
fn stencil_skipped(table: &CostTable, prices: &Prices, from: Depth, cap: DepthCap) -> bool {
    from == Depth::Zero
        && cap.allows(Depth::Full)
        && threshold(table, prices, from, Depth::Stencil).saturating_mul(SKIP_FACTOR)
            >= threshold(table, prices, from, Depth::Full)
}

/// The depth a function at `at` moves to with `runs` runs, at most `cap`: the deepest of its deeper targets
/// (`Stencil`, then `Full`) whose `threshold` the runs reach, skipping `Stencil` where `stencil_skipped`.
/// `at` where none is reached.
pub fn next_depth(
    table: &CostTable,
    prices: &Prices,
    at: Depth,
    runs: u64,
    cap: DepthCap,
) -> Depth {
    [Depth::Stencil, Depth::Full]
        .into_iter()
        .filter(|&to| to > at && cap.allows(to))
        .filter(|&to| !(to == Depth::Stencil && stencil_skipped(table, prices, at, cap)))
        .filter(|&to| runs >= threshold(table, prices, at, to))
        .last()
        .unwrap_or(at)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The seeds at one core (`CompileWallShare` a whole compile), no invalidations, λ at its prior.
    fn seeds() -> (CostTable, Prices) {
        let table = CALIBRATED.with(CostKind::CompileWallShare, PER_MILLE);
        let prices = Prices {
            lambda_milli: 43 * PER_MILLE,
            mu_milli: 0,
            p_permille: 0,
        };
        (table, prices)
    }

    #[test]
    fn the_seed_thresholds_are_the_formula_at_the_seeds() {
        // R01 = (1000 x 48000 + 1000 x 43 x 1024) / (1000 x (40 - 20)) = 4601.6, rounded up.
        // R02 = (1000 x 64000 + 1000 x 43 x 1024) / (1000 x (40 - 12)) = 3858.3, rounded up.
        // R12 = (1000 x 64000 + 1000 x 43 x 1024) / (1000 x (20 - 12)) = 13504.
        let (table, prices) = seeds();
        assert_eq!(threshold(&table, &prices, Depth::Zero, Depth::Stencil), 4602);
        assert_eq!(threshold(&table, &prices, Depth::Zero, Depth::Full), 3859);
        assert_eq!(threshold(&table, &prices, Depth::Stencil, Depth::Full), 13504);
        assert_eq!(threshold(&table, &prices, Depth::Full, Depth::Zero), 0);
    }

    #[test]
    fn the_seeds_skip_the_stencil_when_the_full_depth_is_allowed() {
        // 2 x 4602 >= 3859: a function with 3859 runs goes straight to full facts.
        let (table, prices) = seeds();
        assert_eq!(next_depth(&table, &prices, Depth::Zero, 3858, DepthCap(Depth::Full)), Depth::Zero);
        assert_eq!(next_depth(&table, &prices, Depth::Zero, 3859, DepthCap(Depth::Full)), Depth::Full);
    }

    #[test]
    fn a_cap_below_full_keeps_the_stencil_step() {
        let (table, prices) = seeds();
        assert_eq!(next_depth(&table, &prices, Depth::Zero, 4601, DepthCap::B_JIT), Depth::Zero);
        assert_eq!(next_depth(&table, &prices, Depth::Zero, 4602, DepthCap::B_JIT), Depth::Stencil);
    }

    #[test]
    fn a_stencil_moves_to_full_at_its_own_threshold() {
        let (table, prices) = seeds();
        assert_eq!(next_depth(&table, &prices, Depth::Stencil, 13503, DepthCap::DEFAULT), Depth::Stencil);
        assert_eq!(next_depth(&table, &prices, Depth::Stencil, 13504, DepthCap::DEFAULT), Depth::Full);
    }

    #[test]
    fn invalidations_raise_the_threshold() {
        let (table, prices) = seeds();
        let invalidated = Prices { p_permille: PER_MILLE, ..prices };
        assert!(
            threshold(&table, &invalidated, Depth::Zero, Depth::Full)
                > threshold(&table, &prices, Depth::Zero, Depth::Full)
        );
    }
}
