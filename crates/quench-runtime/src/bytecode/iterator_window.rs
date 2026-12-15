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
mod tests {
    use super::*;

    #[test]
    fn iterator_results_fit_exactly_and_never_overlap_inputs() {
        for count in 0..=u16::MAX {
            let base = Register::from_raw(7);
            let layout = IteratorWindow::checked(base, usize::from(count), u16::MAX);
            assert_eq!(
                layout.is_some(),
                11 + u32::from(count) <= u32::from(u16::MAX)
            );
            if let Some(layout) = layout {
                let results = layout.results();
                assert_eq!(results.end(), 11 + u32::from(count));
                assert!(layout.inputs().into_iter().all(|r| !results.contains(r)));
                let end = base.raw() + layout.width();
                assert_eq!(
                    IteratorWindow::checked(base, usize::from(count), end),
                    Some(layout)
                );
                assert!(IteratorWindow::checked(base, usize::from(count), end - 1).is_none());
            }
        }
        assert!(IteratorWindow::checked(Register::from_raw(0), usize::MAX, u16::MAX).is_none());
    }
}
