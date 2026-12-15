//! The two operation pairs Temporal defines: add or subtract, and until or since.

/// Whether an arithmetic operation adds its duration or subtracts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arithmetic {
    Add,
    Subtract,
}

impl Arithmetic {
    /// `1` for `Add` and `-1` for `Subtract`.
    pub const fn sign(self) -> i128 {
        match self {
            Self::Add => 1,
            Self::Subtract => -1,
        }
    }
}

/// Whether a difference is measured from the receiver (`Until`) or to the receiver (`Since`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DifferenceDirection {
    Until,
    Since,
}

impl DifferenceDirection {
    /// `1` for `Until` and `-1` for `Since`.
    pub const fn sign(self) -> i128 {
        match self {
            Self::Until => 1,
            Self::Since => -1,
        }
    }
}
