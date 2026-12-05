//! What each execution mode lets run: the one place a mode is classified.

use crate::vm::ExecutionMode;

impl ExecutionMode {
    /// Whether the tiers compile hot code while the program runs.
    #[inline(always)]
    pub fn compiles(self) -> bool {
        self == Self::Compiled
    }

    /// Whether any native code runs, linked ahead or compiled on demand.
    #[inline(always)]
    pub fn runs_native(self) -> bool {
        self != Self::Interpreted
    }
}
