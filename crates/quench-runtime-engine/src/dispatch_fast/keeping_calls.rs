//! Keeping calls: the calls that keep their activations and their construction.

use super::*;

/// What `construct_keeping_activation_in_lane` made of a construction.
pub(super) enum KeepingConstruction {
    /// The callee's registers and first record.
    Activated(Registers, Ip),
    /// The construction's result, whose body ran without an activation: its site completes
    /// with it.
    Finished(Value),
}

script_handler! {
    /// `f.apply(this, arguments)` of the running activation's forwarded `arguments`
    /// (`CallForwardingArguments`): `f` runs frameless with the values the activation, or
    /// the frame, kept, as `Vm::try_inline_call_apply` pushes it. Any other call takes the
    /// general path.
    pub(super) fn forward_call_miss<>(cx, r, ip, i, view) {
        match forward_activation_in_lane(cx, r, ip, i) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// The tier prologue a frameless activation of a function the tier may claim starts at
    /// (`LaneView::claim_for_tier`): the activation continues where the tier's native run
    /// completes it (`Vm::js_tier_activation_entry`), else at its first record; claiming never
    /// changes how a function is called.
    #[inline(never)]
    pub(super) fn tier_prologue_in_lane<>(cx, r, ip, i, view) {
        // The staged row answers the same continuation (`EntryHost::tier`); this is its miss body.
        let resumed = tier_prologue_resumed(cx, r, view, i.imm(), usize::from(i.a));
        resume!(cx, resumed)
    }
}

script_handler! {
    /// The prologue record of a function whose lane body specialized (`LaneView::specialize_lane_body`):
    /// it runs the body on the activation's registers and continues where the body left, testing
    /// nothing the specialization proved (`body_inlined_activation_in_lane`).
    #[inline(never)]
    pub(super) fn body_entry_in_lane<>(cx, r, ip, i, view) {
        // The staged row answers the same continuation (`EntryHost::body`); this is its miss body.
        let resumed = body_calls::enter_published_body(cx, ip, r, view, i.imm(), i.b != 0);
        resume!(cx, resumed)
    }
}

#[quench_macros::ext(DispatchFastVm5)]
impl Vm {
    /// The dense capture slots of `callee`'s environment (`EnvironmentSlots::native_dense_view`),
    /// as values and count, or none: what an inlined frame of it reads its captures from.
    pub(crate) fn callee_capture_slots(&self, callee: Value) -> (usize, usize) {
        self.script_call_entry(callee)
            // SAFETY: as `Vm::script_call_entry`; a live environment's slots never move.
            .and_then(|target| unsafe {
                quench_runtime::tier_surface::EnvironmentSlots::native_storage_view(capture_reads(
                    (*target).capture,
                ))
            })
            .map_or((0, 0), |(values, len)| (values.addr(), len))
    }
}
