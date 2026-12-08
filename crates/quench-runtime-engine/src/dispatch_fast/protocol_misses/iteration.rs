//! Protocol misses of iterator and generator steps (`protocol_family::ITERATION`): the in-place steps of
//! `iteration_steps`.

use super::super::*;

/// A plain iterator step (`iterator_step_miss`).
pub(crate) const STEP: u8 = 0;
/// A for-of step whose `done` and `value` the loop reads emitted (`iterator_step_reads_miss::<false>`).
pub(crate) const READS_EMITTED: u8 = 1;
/// A for-of step whose `done` and `value` the loop reads threaded (`iterator_step_reads_miss::<true>`).
pub(crate) const READS_THREADED: u8 = 2;
/// A destructuring step (`iterator_step_binding_miss`).
pub(crate) const BINDING: u8 = 3;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::ITERATION | parameters })`).
pub(crate) const fn iteration_miss_of(parameters: u8) -> Handler {
    match parameters {
        READS_EMITTED => iterator_step_reads_miss::<false> as Handler,
        READS_THREADED => iterator_step_reads_miss::<true> as Handler,
        BINDING => iterator_step_binding_miss as Handler,
        _ => iterator_step_miss as Handler,
    }
}
