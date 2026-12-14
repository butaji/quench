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

/// `forward_call_miss` past its record: the bound target's keeping activation, or the exit the
/// binding left.
fn forward_call_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let mut slot = None;
    let (target, kept, this) = match forward_binding_in_lane(cx, (r, ip), i, &mut slot) {
        Ok(bound) => bound,
        Err(next) => return Resumed::Exit(next),
    };
    let call = &mut LaneKeepingCall::new::<false>(cx, (r, ip), target, kept, (this, false), None);
    Resumed::of_activation(step_activation_of(&mut Concrete::new(std::ptr::null()), call, ()), view)
}

miss_projection! {
    /// `f.apply(this, arguments)` of the running activation's forwarded `arguments`
    /// (`CallForwardingArguments`): `f` runs frameless with the values the activation, or
    /// the frame, kept, as `Vm::try_inline_call_apply` pushes it. Any other call takes the
    /// general path.
    pub(super) fn forward_call_miss<>(cx, r, ip, i, view) chain [
        resume forward_call_resumed(cx, r, ip, i, Carried::script_in(cx, view))
    ]
}

