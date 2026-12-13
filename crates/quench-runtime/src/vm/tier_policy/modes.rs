//! What each execution mode lets run: the one place a mode is classified.

use crate::vm::ExecutionMode;

impl ExecutionMode {
    /// Whether the tiers compile hot code while the program runs.
    #[inline]
    pub(crate) fn compiles(self) -> bool {
        self == Self::Compiled
    }

    /// Whether any native code runs, linked ahead or compiled on demand.
    #[inline]
    pub(crate) fn runs_native(self) -> bool {
        self != Self::Interpreted
    }
}
