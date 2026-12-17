//! Stack access: the lane stack words, entries and storage the lane reads.

use super::*;

#[quench_macros::ext(DispatchFastStackAccess)]
impl Vm {
    /// The words a lane run's direct calls push onto (`compiled::DirectCallee`), bound together: the
    /// per-entry words (`stack_entry_in_lane`) and the storage's addresses (`stack_storage_in_lane`).
    pub(crate) fn stack_words_in_lane(&mut self, frames: usize) -> LaneStackWords {
        let entry = self.stack_entry_in_lane(frames);
        LaneStackWords {
            entry,
            storage: self.stack_storage_in_lane(),
        }
    }

    /// The per-entry words a lane run's direct calls push onto (`stack_words_in_lane`): the end of the
    /// `frames` activations the run may nest above the activations' top, bounded by what the lane may
    /// still make of them, and the end of the values' capacity. It also binds the frame counts the
    /// run's emitted pushes check, which change at every entry.
    pub(crate) fn stack_entry_in_lane(&mut self, frames: usize) -> LaneStackEntry {
        let stack = &mut self.lane_stack;
        let frames = frames.min(
            stack
                .activation_limit
                .get()
                .saturating_sub(stack.activation_count() + 1),
        );
        // A run's direct calls push native frames (plain headers with a body-table entry) over the
        // plain frames where they are: no spill at entry. A run admitting no frames pushes none
        // (its bound is the top itself, so every push refuses to the helper row).
        // SAFETY: reads the records' top alone; no reference into them lives.
        let records = unsafe { &mut *stack.activation_records.get() };
        let frames_end = records.top_ptr().wrapping_add(frames).addr();
        // SAFETY: the values' capacity bounds the vector's own allocation.
        let values_end = unsafe { stack.values.as_mut_ptr().add(stack.values.capacity()) }.addr();
        bind_entry_counts(stack, frames);
        LaneStackEntry {
            frames_end,
            values_end,
        }
    }

    /// The addresses of the lane stack's storage a lane run's direct calls push through
    /// (`LaneStackStorage`). Unlike `stack_entry_in_lane`, this changes nothing.
    pub(crate) fn stack_storage_in_lane(&self) -> LaneStackStorage {
        let stack = &self.lane_stack;
        // SAFETY: reads the records' top word's address alone; no reference into them is made.
        let records = unsafe { &*stack.activation_records.get() };
        LaneStackStorage {
            values_top: stack.values.top_word().addr(),
            activations_top: records.top_word().addr(),
            plain_depth: (&raw const stack.plain).expose_provenance(),
            plain_depth_limit: stack.headers.plain_depth_limit.as_ptr().addr(),
            activation_count: stack.headers.frames_below.as_ptr().addr(),
            activation_limit: std::ptr::NonNull::from(&stack.activation_limit),
            body_table: stack.headers.body_table.as_ptr().addr(),
            invalidation_table: stack.headers.invalidation_table.as_ptr().addr(),
            body_top: stack.headers.body_top.as_ptr().addr(),
            native_table: stack.headers.native_table.as_ptr().addr(),
        }
    }
}

/// Bind the frame counts a run's emitted pushes check, at entry: `body_top` at the total count, the
/// plain frames below, and the plain depth limit the run admits (`frames`).
fn bind_entry_counts(stack: &LaneStack, frames: usize) {
    // Only emitted code reads body_top, and only after a binding: its pushes and pops keep it at the
    // total count within the run. Between runs it is stale either way: a record the general loop
    // stepped may push an ordinary frame the counter does not see (an image body steps records it
    // cannot run), and a run bound inside an activation Rust pushed counts that activation, which
    // Rust pops without the counter. The binding is its one authority.
    stack.headers.body_top.set(stack.activation_count());
    stack.headers.frames_below.set(stack.frames_below_plain());
    // A binding that admits no direct-call frames admits no native headers either: a run with a
    // pending activation (a cell body entered as the context's leaf, `enter_cell_body_in_lane`)
    // has its caller still unmaterialized, and a header pushed over it would end above the
    // activation the leaf becomes, with a stale caller (earley-boyer under --u-jit). Its calls
    // take the helper row, which materializes the leaf first (`native_frames::in_innermost_frame`).
    stack.headers.plain_depth_limit.set(if frames != 0 {
        stack.activation_limit.get().min(LANE_STACK_ACTIVATIONS)
    } else {
        0
    });
}
