//! Cost semantics: a row's cost in exact instructions (`Ir`), and the promotion rule that prices a unit's compile
//! against the Ir its entries save. The dimensions are newtypes (`quantities`), the calibrated table is `table`, and
//! the arithmetic below is the only place that combines them. Cost adds along composition, so the cheapest plan is an
//! argmin over sums.

mod body;
mod quantities;
mod table;

pub use body::{BodyEdge, BodyEntries};
pub use quantities::{Bytes, Ir, IrPerByte, Runs};
pub use table::{CALIBRATED, CostKind, CostTable};

use crate::depth::{Depth, DepthCap};

/// Parts per thousand: the unit of `CompileWallShare`, of `Prices::mu_milli` and of `Prices::p_permille`, and the
/// scale of `IrPerByte`.
pub const PER_MILLE: u64 = 1000;

/// The dependency a unit's code rests on. The change that retires it is counted in its class (`vm::cost_facts`),
/// and each class has its own p.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyClass {
    /// A site's operand feedback.
    Feedback,
    /// An object's shape or layout.
    Shape,
    /// A callee's identity: a prototype, a global or a constant root.
    Callee,
}

impl DependencyClass {
    /// The number of classes: one `p` each in `Prices`.
    pub const COUNT: usize = Self::Callee as usize + 1;
}

/// A promotable unit: `ops` bytecodes, each run `trips` times per entry, and `entry` paid on every entry
/// (`CostKind::BodyEntry` for a lane body, `CostKind::RegionEntry` for a loop region), resting on `class`. `ops` is a
/// count of bytecodes; `trips` is the runs per entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub ops: u64,
    pub trips: Runs,
    pub entry: CostKind,
    pub class: DependencyClass,
}

impl Unit {
    /// A lane body of `ops` ops: one run per entry.
    pub const fn body(ops: u64, class: DependencyClass) -> Self {
        Self { ops, trips: Runs::ONE, entry: CostKind::BodyEntry, class }
    }

    /// A loop region of `ops` ops whose entries run `trips` iterations each.
    pub const fn region(ops: u64, trips: Runs) -> Self {
        Self { ops, trips, entry: CostKind::RegionEntry, class: DependencyClass::Feedback }
    }
}

/// The online prices the promotion rule reads (`threshold`). `lambda` is λ = T/M in Ir per resident byte.
/// `mu_milli` is the startup multiplier μ, times 1000: it scales the cost of a promotion while the program has not
/// produced its first result (`vm::cost_facts`). `p_permille[class]` is the chance a unit of `class` is invalidated
/// after warm-up, times 1000. The process measures them (`vm::cost_facts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prices {
    pub lambda: IrPerByte,
    pub mu_milli: u64,
    pub p_permille: [u64; DependencyClass::COUNT],
}

impl Prices {
    /// `p` of `class`, per mille.
    fn p(&self, class: DependencyClass) -> u64 {
        self.p_permille[class as usize]
    }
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
fn exec_per_op(table: &CostTable, depth: Depth) -> Ir {
    let index = (depth as usize).min(EXEC_KINDS.len() - 1);
    table.ir(EXEC_KINDS[index])
}

/// The Ir `ops` ops at `depth` execute over `trips` runs: `e_depth ops trips`.
pub fn executed_ir(table: &CostTable, depth: Depth, ops: u64, trips: Runs) -> Ir {
    exec_per_op(table, depth).per_ops(ops) * trips
}

/// The Ir one entry of `unit` saves going from `from` to `to`, net of its entry: `(e_from - e_to) ops trips - entry`.
/// `None` where it saves nothing. Saturate positive savings after subtracting the entry
/// cost so increasing work (including an unbounded trip prior) can never revoke repayment.
pub fn entry_saving(table: &CostTable, unit: Unit, from: Depth, to: Depth) -> Option<Ir> {
    let per_op = i128::from(exec_per_op(table, from).0) - i128::from(exec_per_op(table, to).0);
    let net = per_op
        .saturating_mul(i128::from(unit.ops))
        .saturating_mul(i128::from(unit.trips.0))
        .saturating_sub(i128::from(table.ir(unit.entry).0));
    (net > 0).then(|| Ir(u64::try_from(net).unwrap_or(u64::MAX)))
}

/// Whether one entry of `unit` repays its entry going from `from` to `to`: the Ir it saves exceed its entry's cost.
pub fn repays_entry(table: &CostTable, unit: Unit, from: Depth, to: Depth) -> bool {
    entry_saving(table, unit, from, to).is_some()
}

/// The entries after which promoting `unit` from `from` to `to` pays (deterministic ski rental, 2-competitive):
/// `R* = mu ((1+p) c_to + lambda m_to) ops / saving`, with `c_to` the compile share (`CompileWallShare` of the compile
/// row) and `saving` the Ir an entry saves (`entry_saving`), in exact integer arithmetic rounded up. `Runs::ZERO` where
/// `to` is not deeper, `Runs::MAX` where the unit does not repay its entry.
pub fn threshold(table: &CostTable, prices: &Prices, unit: Unit, from: Depth, to: Depth) -> Runs {
    if to <= from {
        return Runs::ZERO;
    }
    let Some(saving) = entry_saving(table, unit, from, to) else {
        return Runs::MAX;
    };
    let (compile, bytes) = promotion_kinds(to);
    // Per op, scaled by PER_MILLE^2: the compile's (1+p) and wall share, and lambda's per-mille scale.
    let compile_ir = u128::from(table.ir(compile).0) * u128::from(table.per_mille(CostKind::CompileWallShare));
    let per_op = u128::from(PER_MILLE + prices.p(unit.class)) * compile_ir
        + u128::from(PER_MILLE) * u128::from(prices.lambda.0) * u128::from(table.bytes(bytes).0);
    // mu's per-mille scale completes PER_MILLE^3, the scale of the saving's denominator.
    let outlay = per_op * u128::from(unit.ops) * u128::from(prices.mu_milli);
    let scale = u128::from(PER_MILLE).pow(SCALE_FACTORS) * u128::from(saving.0);
    u64::try_from(outlay.div_ceil(scale)).map(Runs).unwrap_or(Runs::MAX)
}

/// The per-mille factors the saving's denominator carries: the (1+p) price, the wall share and lambda's scale in
/// `threshold`, then mu's, so the denominator is `PER_MILLE^SCALE_FACTORS`.
const SCALE_FACTORS: u32 = 3;

/// Depth `from` may skip: a promotion to `Stencil` from `Zero` is skipped when `R*_{0->1} >= R*_{0->2} / 2`
/// (`2 R*_{0->1} >= R*_{0->2}`) and `Full` is allowed, so the function goes straight to full facts.
const SKIP_FACTOR: u64 = 2;

/// The thresholds of one unit under one set of prices: the entries each promotion step needs (`threshold`). A pure
/// function of `(table, prices, unit)`; a memo caches it and recomputes it when the unit or the prices change (the
/// table is the process's calibration, fixed for the process), so an entry's decision compares its count against
/// these numbers and computes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    zero_to_stencil: Runs,
    zero_to_full: Runs,
    stencil_to_full: Runs,
}

impl Gate {
    /// The thresholds of `unit` at `prices` under `table`.
    pub fn of(table: &CostTable, prices: &Prices, unit: Unit) -> Self {
        Self {
            zero_to_stencil: threshold(table, prices, unit, Depth::Zero, Depth::Stencil),
            zero_to_full: threshold(table, prices, unit, Depth::Zero, Depth::Full),
            stencil_to_full: threshold(table, prices, unit, Depth::Stencil, Depth::Full),
        }
    }

    /// The entries from `from` to `to`; `Runs::MAX` for a step the gate does not price.
    fn step(&self, from: Depth, to: Depth) -> Runs {
        match from {
            Depth::Zero => match to {
                Depth::Stencil => self.zero_to_stencil,
                Depth::Full => self.zero_to_full,
                Depth::Zero | Depth::Closed => Runs::MAX,
            },
            Depth::Stencil => match to {
                Depth::Full => self.stencil_to_full,
                Depth::Zero | Depth::Stencil | Depth::Closed => Runs::MAX,
            },
            Depth::Full | Depth::Closed => Runs::MAX,
        }
    }

    /// Whether the promotion of `from` to `Stencil` is skipped under `cap`: see `SKIP_FACTOR`.
    fn skips_stencil(&self, from: Depth, cap: DepthCap) -> bool {
        from == Depth::Zero
            && cap.allows(Depth::Full)
            && self.step(from, Depth::Stencil).scaled(SKIP_FACTOR) >= self.step(from, Depth::Full)
    }

    /// The deeper targets (`Stencil`, then `Full`) a unit at `at` may move to under `cap`, skipping `Stencil` where
    /// `skips_stencil`.
    fn reachable(&self, at: Depth, cap: DepthCap) -> impl Iterator<Item = Depth> + '_ {
        [Depth::Stencil, Depth::Full]
            .into_iter()
            .filter(move |&to| to > at && cap.allows(to))
            .filter(move |&to| !(to == Depth::Stencil && self.skips_stencil(at, cap)))
    }

    /// The depth a unit at `at` moves to with `runs` entries, at most `cap`: the deepest reachable target whose
    /// threshold the runs reach. `at` where none is reached.
    pub fn next(&self, at: Depth, runs: Runs, cap: DepthCap) -> Depth {
        self.reachable(at, cap).filter(|&to| runs >= self.step(at, to)).last().unwrap_or(at)
    }

    /// The fewest entries after which `next` moves a unit at `at` under `cap`: the least threshold of its reachable
    /// targets. `Runs::MAX` where none is reachable.
    pub fn first_move(&self, at: Depth, cap: DepthCap) -> Runs {
        self.reachable(at, cap).map(|to| self.step(at, to)).min().unwrap_or(Runs::MAX)
    }
}

/// One bench's measured cost per tier, in the order the tiers are written: a lower tier costs more.
#[derive(Clone, Copy, Debug)]
pub struct Measured {
    pub bench: &'static str,
    pub interp: Ir,
    pub bjit: Ir,
    pub ujit: Ir,
    pub aot: Option<Ir>,
    pub default: Ir,
}

/// The links of the tier order, in the order `broken_links` reports them.
const TIER_LINKS: usize = 4;

/// The tier order's links that `m` breaks, each named as the order writes it, `None` where the link holds: b-jit
/// no costlier than no-jit, u-jit than b-jit, aot than u-jit, and default than the cheapest of the four tiers.
pub const fn broken_links(m: &Measured) -> [Option<&'static str>; TIER_LINKS] {
    let (interp, bjit, ujit, default) = (m.interp.0, m.bjit.0, m.ujit.0, m.default.0);
    let aot_breaks = match m.aot {
        Some(aot) => aot.0 > ujit,
        None => false,
    };
    let default_breaks = default > interp || default > bjit || default > ujit;
    [
        broken(bjit > interp, "b-jit > no-jit"),
        broken(ujit > bjit, "u-jit > b-jit"),
        broken(aot_breaks, "aot > u-jit"),
        broken(default_breaks, "default > min(no-jit, b-jit, u-jit)"),
    ]
}

/// The link's name when `breaks`, `None` when it holds.
const fn broken(breaks: bool, link: &'static str) -> Option<&'static str> {
    if breaks { Some(link) } else { None }
}

/// The tier order holds for one bench: no link of `broken_links` breaks.
pub const fn order_holds(m: &Measured) -> bool {
    let links = broken_links(m);
    let mut at = 0;
    while at < TIER_LINKS {
        if links[at].is_some() {
            return false;
        }
        at += 1;
    }
    true
}

#[cfg(test)]
mod tests;
