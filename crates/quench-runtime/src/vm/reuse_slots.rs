//! The objects, buffers and sizes a VM keeps for reuse (`ReuseSlots`).

use super::*;

/// Objects, buffers and sizes kept for reuse instead of made anew.
#[quench_macros::test_visible]
pub struct ReuseSlots {
    /// Owners with out-of-cell edges at the previous collection, which sizes the next index.
    pub(super) owned_root_count: usize,
    // Boxed: pooled frames are reused as the `Box<Frame>` the stack and generators hold.
    #[allow(clippy::vec_box)]
    pub(super) frames: Vec<Box<Frame>>,
    /// Emptied call stacks of finished general loops, one per nesting level reached: a loop
    /// takes one on entry, so running a job allocates no stack of its own.
    pub call_stacks: Vec<Vec<dispatch_frame::PendingGeneralCall>>,
    /// The one `{ value, done }` result a lane iterator step reuses (`Vm::reused_iterator_result`),
    /// `undefined` until the first; cleared with `iterator_result_header`.
    pub(super) iterator_result: Value,
    /// The one `[key, value]` pair a for-of step over entries reuses when the step's value goes
    /// only to an array pattern (`Vm::iterator_item_value`), `undefined` until the first;
    /// cleared with `reused_iterator_result`.
    pub(super) entry_pair: Value,
    /// Whether the entry step running now may yield `shared_entry_pair`
    /// (`iterator_step_reads_miss`).
    pub(super) share_entry_pair: bool,
    /// A spent await state no reaction, job or continuation names, which the next await
    /// arms instead of allocating one (`Vm::armed_await_state`); `undefined` when there is
    /// none. A root, so it outlives collections; cleared with the heap it belongs to.
    pub(super) await_state: Value,
}

impl ReuseSlots {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            owned_root_count: 0,
            frames: vec![],
            call_stacks: vec![],
            iterator_result: Value::UNDEFINED,
            entry_pair: Value::UNDEFINED,
            share_entry_pair: false,
            await_state: Value::UNDEFINED,
        }
    }
}
