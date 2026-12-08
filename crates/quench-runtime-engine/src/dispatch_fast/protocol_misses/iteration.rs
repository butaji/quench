//! Protocol misses of iterator and generator steps (`protocol_family::ITERATION`), all one body
//! (`iteration_steps::iteration_step_miss`).

/// A plain iterator step.
pub(crate) const STEP: u8 = 0;
/// A for-of step over an array whose values the loop reads emitted.
pub(crate) const READS_EMITTED: u8 = 1;
/// A for-of step over an array whose values the loop reads threaded.
pub(crate) const READS_THREADED: u8 = 2;
/// A destructuring step.
pub(crate) const BINDING: u8 = 3;

