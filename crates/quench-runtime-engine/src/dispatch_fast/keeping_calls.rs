//! Keeping calls: the calls that keep their activations and their construction.

use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;

/// What `construct_keeping_binding_in_lane` made of a construction.
pub(super) enum KeepingConstruction<'a> {
    /// The callee's keeping activation, which the handler runs (`step_activation_of`).
    Activate(LaneKeepingCall<'a>),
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
        let mut slot = None;
        let (target, kept, this) = match forward_binding_in_lane(cx, (r, ip), i, &mut slot) {
            Ok(bound) => bound,
            Err(next) => return next,
        };
        let call = &mut LaneKeepingCall::new::<false>(cx, (r, ip), target, kept, (this, false), None);
        match step_activation_of(&mut Concrete::new(std::ptr::null()), call, ()) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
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
