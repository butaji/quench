//! Composite call row of the construct call family (call protocol v2): composed from the staged
//! protocol rows (`protocol`), Stage-generic, no alloc or std, so every tier runs the same rows.
//!
//! A `new` of a script constructor shares the protocol's callee identity (`guard_callee`), room
//! (`call::admit_room`), window (`fill_window` / `fill_call`) and frame push with a plain call.
//! What is its own, and written here once:
//!
//! - admission: the run constructs in place and no construction is pending
//!   (`admit_construct`, from `admit_construct_run` and `guard_unpending`);
//! - frame: the receiver is the activation's `this`, context word `frame::CONTEXT_THIS`, beside
//!   its environment and captures, as every entered window's (`protocol::write_context`);
//!   the receiver itself is the plan's (the interpreter's plans answer an `Option`) or, for the
//!   direct construction, `invoke::callee_this`'s;
//! - completion: [[Construct]] yields a returned object, else the receiver the frame holds
//!   (`complete_construct`, `construct_value`); a skipped forwarding constructor's
//!   construction (`Completion::Forwarder`) yields its receiver whatever the method returned
//!   (`concrete_forwarder_value`). Whether a value is an object is the tier's answer
//!   (`object`): the interpreter's (`Vm::is_object_like`) reads the heap's cell, which no word
//!   rule decides.
//!
//! The direct (JIT) construction through an initializer is `invoke::enter_direct`, whose
//! receiver rule is `invoke::callee_this`'s `allocates_receiver` arm and whose completion is
//! `protocol::complete_call` with the receiver.

use super::concrete_projection::concrete_projection;
use super::Stage;
use super::frame;
use super::protocol::context_at;
use super::region::Region;

/// The words a lane construction is admitted on, each read by the tier from where it lives:
/// `calls` and `constructs` are the run's the lane's script-host condition and
/// `LaneContext::script_constructs` (nonzero where set), `pending` is nonzero where a
/// construction is pending (`Vm::construct_target`) or the lane stack refuses
/// (`LaneStack::refuses`).
#[derive(Clone, Copy)]
pub struct ConstructGate<W> {
    pub calls: W,
    pub constructs: W,
    pub pending: W,
}

/// Continues where the run activates script calls and constructs in place: reads `calls` and
/// `constructs`, writes nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_construct_run<S: Stage>(
    stage: &mut S,
    calls: S::Word,
    constructs: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let calls = stage.ne_imm(calls, 0u64);
    let constructs = stage.ne_imm(constructs, 0u64);
    let admits = stage.all(calls, constructs);
    stage.guard(admits, miss)
}

/// Continues where no construction is pending: reads `pending`, writes nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn guard_unpending<S: Stage>(
    stage: &mut S,
    pending: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let idle = stage.eq_imm(pending, 0u64);
    stage.guard(idle, miss)
}

/// The admission of a lane construction (`ConstructGate`'s words): the run constructs in place and no
/// construction is pending. One miss for both; a tier that tells them apart runs
/// `admit_construct_run` and `guard_unpending` itself.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_construct<S: Stage>(
    stage: &mut S,
    calls: S::Word,
    constructs: S::Word,
    pending: S::Word,
    miss: S::Miss,
) -> Option<()> {
    admit_construct_run(stage, calls, constructs, miss)?;
    guard_unpending(stage, pending, miss)
}

/// The host work of a planned construction (`step_planned_construct_of`): the run's admission words,
/// or none where the form that moved here proved them; the receiver the callee's plan makes, which
/// the host allocates; and the construction's completion with it.
pub trait PlannedConstruct<S: Stage> {
    type Out;
    type Declined;
    fn gate(&mut self, stage: &mut S) -> Option<ConstructGate<S::Word>>;
    fn receiver(&mut self, stage: &mut S) -> Result<S::Word, Self::Declined>;
    fn finish(&mut self, stage: &mut S, this: S::Word) -> Self::Out;
}

/// A construction the callee's plan makes without its call target: the admission
/// (`admit_construct`, leaving at `miss` as `Err(None)`), then the planned receiver, which the plan
/// may decline (`Err(Some)`), then the completion.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_planned_construct_of<S: Stage, P: PlannedConstruct<S>>(
    stage: &mut S,
    call: &mut P,
    miss: S::Miss,
) -> Result<P::Out, Option<P::Declined>> {
    if let Some(gate) = call.gate(stage)
        && admit_construct(stage, gate.calls, gate.constructs, gate.pending, miss).is_none()
    {
        return Err(None);
    }
    let this = call.receiver(stage).map_err(Some)?;
    Ok(call.finish(stage, this))
}

concrete_projection!(
    /// `admit_construct` on machine words, for the interpreter's construct handlers.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_admits_construct(
        calls: bool as u64::from(calls),
        constructs: bool as u64::from(constructs),
        pending: bool as u64::from(pending),
    ) -> bool => admit_construct, admitted
);

concrete_projection!(
    /// `admit_construct_run` on machine words.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_admits_construct_run(
        calls: bool as u64::from(calls),
        constructs: bool as u64::from(constructs),
    ) -> bool => admit_construct_run, admitted
);

concrete_projection!(
    /// `guard_unpending` on machine words.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_unpending(pending: bool as u64::from(pending)) -> bool => guard_unpending, admitted
);

/// [[Construct]]'s value of a constructor that returned `value`: `value` where `object` (it is
/// an object), else `receiver`. Pure.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn construct_value<S: Stage>(
    stage: &mut S,
    value: S::Word,
    receiver: S::Word,
    object: S::Cond,
) -> S::Word {
    stage.select(object, value, receiver)
}

/// The completion of a construction's activation whose window is `window` and which returned
/// `value`: `value` where `object`, else the receiver, read from `frame::CONTEXT_THIS` below the
/// window only on that path.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn complete_construct<S: Stage>(
    stage: &mut S,
    window: S::Word,
    value: S::Word,
    object: S::Cond,
) -> S::Word {
    stage.choose(
        object,
        #[inline(always)] |_| value,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            stage.load_u64(
                Region::Frame.mutable(),
                window,
                context_at(frame::CONTEXT_THIS),
            )
        },
    )
}

concrete_projection!(
    /// `construct_value` on machine words.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_construct_value(value: u64, receiver: u64, object: bool) -> u64 => construct_value
);

concrete_projection!(
    /// `complete_construct` on machine words: `window` is the returning activation's register 0.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_complete_construct(window: u64, value: u64, object: bool) -> u64 => complete_construct
);

/// The completion of a skipped forwarding constructor (`Completion::Forwarder`): its receiver,
/// whatever the method returned (`_value` is not read). Its body returns `undefined` after the
/// method, so the receiver is the construction's value.
#[inline]
pub fn concrete_forwarder_value(_value: u64, receiver: u64) -> u64 {
    receiver
}

#[cfg(test)]
mod tests;
