//! The frame layout of a generic iterator call, shared by allocation, validation and execution.
use super::{Register, RegisterWindow};

/// The iterator, state and control occupy the first three registers. The fourth
/// is reserved. Results occupy the remaining consecutive registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IteratorWindow {
    base: Register,
    count: u16,
}

/// The registers a generic iterator call takes before its results: the iterator, state, and control.
const INPUT_COUNT: usize = 3;

impl IteratorWindow {
    const PREFIX: u16 = 4;

    /// Check the exclusive end before any narrowing or register arithmetic.
    pub fn checked(base: Register, results: usize, limit: u16) -> Option<Self> {
        let remaining = limit.checked_sub(base.raw())?.checked_sub(Self::PREFIX)?;
        let count = u16::try_from(results).ok()?;
        (count <= remaining).then_some(Self { base, count })
    }

    /// The interpreter only receives instructions admitted by the bytecode validator.
    pub(crate) fn from_validated(base: Register, count: u16) -> Self {
        Self { base, count }
    }

    pub fn width(self) -> u16 {
        Self::PREFIX + self.count
    }

    pub fn inputs(self) -> [Register; INPUT_COUNT] {
        std::array::from_fn(|index| self.base.offset(index as u16))
    }

    pub fn results(self) -> RegisterWindow {
        RegisterWindow {
            base: self.base.offset(Self::PREFIX),
            count: self.count,
        }
    }
}

#[cfg(test)]
#[path = "iterator_window/tests.rs"]
mod tests;
