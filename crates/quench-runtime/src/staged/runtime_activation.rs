//! Run-time activation row of the call family: a call whose callee no plan fixed, entered by the
//! frame's own activation where the callee has a body the frame enters in place
//! (`CallFrame::call_activate`). Stage-generic, so every tier that resolves callees at run time runs
//! the same decisions; the tier gives the primitives (`CallActivation`).
//!
//! The order, once: a call the frame admits (an ordinary call, no direct eval, a frame that may push)
//! enters its callee's body as an activation, a settling (async) body as its job, and a callee with no
//! entry of its own through the forwarding it may have (a bound or forwarded function); anything else
//! is the VM's call.

use super::Stage;

/// How the frame enters a callee at run time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActivationEntry<T> {
    /// A body the frame pushes as its next activation.
    Body(T),
    /// An async body the frame starts as its job.
    Settles(T),
    /// No entry of the callee's own.
    Unentered,
}

/// A tier's primitives for entering a callee at run time (`step_call_activation_of`).
pub trait CallActivation<S: Stage> {
    /// A callee's resolved entry.
    type Target;
    /// What the call becomes: the step the caller's run ends in.
    type Out;
    /// Whether the frame may enter the call's callee itself.
    fn admits(&mut self, stage: &mut S) -> bool;
    /// How the frame enters the callee.
    fn entry(&mut self, stage: &mut S) -> ActivationEntry<Self::Target>;
    /// The callee's body pushed as the frame's next activation; `None` where it cannot be.
    fn push(&mut self, stage: &mut S, target: Self::Target) -> Option<Self::Out>;
    /// The async body started as its job; `None` where it cannot be.
    fn settle(&mut self, stage: &mut S, target: Self::Target) -> Option<Self::Out>;
    /// The callee entered through its forwarding; `None` where it has none.
    fn forward(&mut self, stage: &mut S) -> Option<Self::Out>;
}

/// The run-time activation of a call; `None` leaves it to the VM's call.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_call_activation_of<S: Stage, A: CallActivation<S>>(
    stage: &mut S,
    activation: &mut A,
) -> Option<A::Out> {
    if !activation.admits(stage) {
        return None;
    }
    match activation.entry(stage) {
        ActivationEntry::Body(target) => activation.push(stage, target),
        ActivationEntry::Settles(target) => activation.settle(stage, target),
        ActivationEntry::Unentered => activation.forward(stage),
    }
}
