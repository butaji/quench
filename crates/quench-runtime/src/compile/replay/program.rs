//! How a finished program's functions can be compiled again: its replay of each function.
use super::*;

impl ProgramReplay {
    /// The ids of the functions a replay can compile.
    #[inline]
    pub(crate) fn replayable(&self) -> impl Iterator<Item = u32> + '_ {
        self.functions.keys()
    }

    /// Whether the load checked the body of the function at `start` alone, with its early errors
    /// found by the semantic analysis (`checked_bodies`).
    pub(in crate::compile) fn checked_at_load(&self, start: u32) -> bool {
        self.checked_bodies.binary_search(&start).is_ok()
    }
}

impl std::fmt::Debug for ProgramReplay {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProgramReplay")
            .field("functions", &self.functions.len())
            .finish_non_exhaustive()
    }
}
