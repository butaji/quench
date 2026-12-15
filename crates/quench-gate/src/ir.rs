//! The unit of an instruction count. `Ir` is an exact count of retired instructions (callgrind's
//! Ir): a function's self cost in the AOT per-function table.

use std::{fmt, num::ParseIntError, ops::Add, str::FromStr};

/// An exact instruction count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ir(pub u64);

impl Ir {
    pub const ZERO: Ir = Ir(0);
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
