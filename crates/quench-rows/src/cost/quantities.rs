//! The dimensions a cost is priced in. Each is a newtype with only its dimensionally valid operators, so bytes cannot
//! be added to instructions and a ratio of instructions is named where it is taken (`Ir::ratio`). A value enters from
//! the calibrated table (`table`), the rule's arithmetic (`cost`), or a measurement (`measured`), and leaves as `get`,
//! for printing and traces only.

use super::PER_MILLE;
use core::ops::{Add, Mul, Sub};

/// Instructions retired (exact Ir): the one dimension the model prices work, entries and compiles in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Ir(pub(super) u64);

impl Ir {
    /// Net savings over a whole entry. Two u64 factors fit in u128. If the
    /// third overflows, even subtracting the largest entry leaves more than
    /// Ir::MAX, so only the final result needs narrowing.
    pub(super) fn net_over(self, ops: u64, trips: Runs, entry: Ir) -> Option<Ir> {
        let gross = (u128::from(self.0) * u128::from(ops)).saturating_mul(u128::from(trips.0));
        let net = gross.saturating_sub(u128::from(entry.0));
        (net > 0).then(|| Ir(u64::try_from(net).unwrap_or(u64::MAX)))
    }

    pub const ZERO: Ir = Ir(0);
    /// The top of the cost order: a cost nothing bounds, which every bound admits.
    pub const MAX: Ir = Ir(u64::MAX);

    /// The measurement edge: a count of retired instructions a calibration or the process observed.
    pub const fn measured(count: u64) -> Self {
        Self(count)
    }

    /// The count, for printing and traces only.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// `self + other`, usable in a const context.
    pub const fn plus(self, other: Ir) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// `self` over `over`: the ratio the break-even rates are read off. The one place Ir divides.
    pub fn ratio(self, over: Ir) -> f64 {
        self.0 as f64 / over.0 as f64
    }

    /// This per-op cost over `count` ops.
    pub(super) const fn per_ops(self, count: u64) -> Self {
        Self(self.0.saturating_mul(count))
    }
}

impl Add for Ir {
    type Output = Ir;
    fn add(self, other: Ir) -> Ir {
        self.plus(other)
    }
}

impl Sub for Ir {
    type Output = Ir;
    fn sub(self, other: Ir) -> Ir {
        Ir(self.0.saturating_sub(other.0))
    }
}

/// The runs of a unit: how many times its ops run, per entry (`Unit::trips`) or as a count of entries, the number a
/// promotion's threshold is in (`threshold`) and a gate compares against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Runs(pub(super) u64);

impl Runs {
    pub const ZERO: Runs = Runs(0);
    pub const ONE: Runs = Runs(1);
    /// Never: the threshold no run count reaches (a unit that does not repay), and unbounded runs.
    pub const MAX: Runs = Runs(u64::MAX);

    /// The measurement edge: a count the engine observed (entries, trips, completions).
    pub const fn measured(count: u64) -> Self {
        Self(count)
    }

    /// The count, for printing and traces only.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// `self` times `factor`, a dimensionless multiplier (a skip factor, a `remaining_divisor`).
    pub const fn scaled(self, factor: u64) -> Self {
        Self(self.0.saturating_mul(factor))
    }

    /// The count as a `u32` (a backward-jump budget), saturating.
    pub fn saturating_u32(self) -> u32 {
        u32::try_from(self.0).unwrap_or(u32::MAX)
    }
}

impl Add for Runs {
    type Output = Runs;
    fn add(self, other: Runs) -> Runs {
        Runs(self.0.saturating_add(other.0))
    }
}

impl Sub for Runs {
    type Output = Runs;
    fn sub(self, other: Runs) -> Runs {
        Runs(self.0.saturating_sub(other.0))
    }
}

impl Mul<Runs> for Ir {
    type Output = Ir;
    fn mul(self, runs: Runs) -> Ir {
        Ir(self.0.saturating_mul(runs.0))
    }
}

/// Resident bytes: the code a unit's compile leaves live, and the heap at a GC epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Bytes(pub(super) u64);

impl Bytes {
    /// The measurement edge: a byte count the calibration or the heap observed.
    pub const fn measured(count: u64) -> Self {
        Self(count)
    }
}

/// λ: Ir per resident byte (T/M), held in per mille so the rule's arithmetic stays exact in integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrPerByte(pub(super) u64);

impl IrPerByte {
    /// The measurement edge: λ in per mille, from the prior or from totals already scaled by `PER_MILLE`.
    pub const fn measured_milli(milli: u64) -> Self {
        Self(milli)
    }

    /// λ = T/M: the executed Ir over the resident bytes it runs in; `None` where no bytes are resident.
    pub fn of(executed: Ir, resident: Bytes) -> Option<Self> {
        match resident.0 {
            0 => None,
            bytes => Some(Self(
                u64::try_from(u128::from(executed.0) * u128::from(PER_MILLE) / u128::from(bytes)).unwrap_or(u64::MAX),
            )),
        }
    }
}
