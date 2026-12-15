//! The unit of an instruction count. `Ir` is an exact count of retired instructions (callgrind's
//! Ir): a run's total, a function's self cost, a recorded ceiling. A rate per loop iteration is a
//! difference of two exact counts over an iteration count, so it is fractional: `Ir::per_iter`
//! yields that f64 explicitly.

use std::{fmt, num::ParseIntError, ops::Add, str::FromStr};

/// An exact instruction count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ir(pub u64);

impl Ir {
    pub const ZERO: Ir = Ir(0);

    /// The rate per iteration of the work `longer` adds over `shorter`, a run `iterations` longer.
    /// Signed by nature: a window that holds a compile can count less than the one before it.
    pub fn per_iter(longer: Ir, shorter: Ir, iterations: u64) -> f64 {
        (longer.0 as f64 - shorter.0 as f64) / iterations as f64
    }
}

impl Add for Ir {
    type Output = Ir;

    fn add(self, other: Ir) -> Ir {
        Ir(self.0.saturating_add(other.0))
    }
}

impl fmt::Display for Ir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Ir {
    type Err = ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Ir)
    }
}
