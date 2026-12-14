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
/// costs in the tier that runs it; the rest are entries, compiles and plans. `PlanPerIr` is the last
/// kind: `CostKind::COUNT` follows from it.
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
}

impl CostKind {
    /// The number of kinds, one value each in a `CostTable`.
    pub const COUNT: usize = Self::PlanPerIr as usize + 1;
}

/// One kind's value in a table's authored form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostRow {
    pub kind: CostKind,
    pub value: u64,
}

/// One value per `CostKind`: the costs the tier models read. A table is data: a recalibration builds
/// another from `CALIBRATED`, and the models read it by kind, never by a constant of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostTable {
    values: [u64; CostKind::COUNT],
}

impl CostTable {
    /// The table of `rows`, which must name every kind exactly once.
    pub const fn new(rows: &[CostRow]) -> Self {
        assert!(rows.len() == CostKind::COUNT, "one row per cost kind");
        let mut values = [0; CostKind::COUNT];
        let mut seen = [false; CostKind::COUNT];
        let mut i = 0;
        while i < rows.len() {
            let slot = rows[i].kind as usize;
            assert!(!seen[slot], "each cost kind is one row");
            seen[slot] = true;
            values[slot] = rows[i].value;
            i += 1;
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

/// The calibrated costs. Values are in Ir, except `CompileWallShare`, a per-mille share.
///
/// Seeded from the ns priors the tier models read before this table, at 4 Ir per ns (a 0.25 ns
/// instruction, the rate the priors' 0.3 ns notes put near):
/// - `InterpPerBytecode`: 10 ns is 40 Ir.
/// - `BasePerBytecode`: 40 x 500 / 1000 = 20 (the b-jit body's share of the interpreter's time).
/// - `AheadPerBytecode`: 40 x 300 / 1000 = 12. `QuickPerBytecode`: 40 x 400 / 1000 = 16.
/// - `BodyEntry`: 330 ns is 1,320 Ir. `RegionEntry`: 140 ns is 560 Ir.
/// - `CompilePerIr`: 2000 ns is 8,000 Ir. `PlanPerIr`: 1500 ns is 6,000 Ir.
/// - `CompileWallShare`: 100 per mille, a share and so kept as it was.
///
/// Every cost is linear in the unit, so the rate changes no pick: each tier's total scales by it alike,
/// and the admission break-evens (the tests that pin them) hold at any rate. 4 keeps every share's
/// division exact, so no rounding moves a break-even either. Calibration (`QUENCH_DEV=ir-mark`, callgrind)
/// replaces these seeds row by row, and recalibration edits this table only.
pub const CALIBRATED: CostTable = CostTable::new(&[
    CostRow { kind: CostKind::InterpPerBytecode, value: 40 },
    CostRow { kind: CostKind::BasePerBytecode, value: 20 },
    CostRow { kind: CostKind::AheadPerBytecode, value: 12 },
    CostRow { kind: CostKind::QuickPerBytecode, value: 16 },
    CostRow { kind: CostKind::BodyEntry, value: 1_320 },
    CostRow { kind: CostKind::RegionEntry, value: 560 },
    CostRow { kind: CostKind::CompilePerIr, value: 8_000 },
    CostRow { kind: CostKind::CompileWallShare, value: 100 },
    CostRow { kind: CostKind::PlanPerIr, value: 6_000 },
]);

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
