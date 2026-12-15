//! Session types for the call protocol: each turn of a call as typestate, so that a caller cannot read a
//! result before its callee completes, and a caller retired during its call continues only by resuming.
//!
//! A `Session<P>` is a protocol state `P` over the context handle of the running lane. Each transition
//! consumes its session and returns the next one. The callee's completion is the one decode of the status
//! words: `CalleeRuns::complete` reads them through `CallOutcome` and its `LaneStatus` table, and the
//! `CallOutcome` it returns is the session's `Outcome`, one type for every tier. The stencils keep their
//! status words; the Rust side crosses from a leave to a session only where the lane's decoded leave
//! (`LaneExit::Retired`) mints one.

use core::marker::PhantomData;
use quench_bjit::call_record::{CallOutcome, Outcome as LaneCallOutcome, Word, helper_outcome};

/// The outcome of a callee's run: the call outcome every tier decodes its status words into.
pub type Outcome = CallOutcome<Word>;

/// The outcome of a lane helper's call of a body (`LaneCall`): the successor set a helper call row takes, decoded
/// once by `helper_outcome`. Its variants are not the body's (a helper continues, branches or holds), so it is a
/// second explicit set, not a variant of `Outcome`.
pub type HelperOutcome = LaneCallOutcome;

mod sealed {
    pub trait Sealed {}
}

/// A protocol state of a call's session. Sealed: the states are the ones this module names.
pub trait Protocol: sealed::Sealed {}

/// A call's session at state `P`, over the running lane's context handle.
pub struct Session<P: Protocol> {
    context: u64,
    state: P,
}

/// The caller's turn: its call is made, and its arguments are sent next.
pub struct CallerSends<Args>(PhantomData<Args>);

/// The callee's turn: it runs, and the caller holds no result until `complete` decodes its outcome.
pub struct CalleeRuns;

/// The helper's turn: a lane helper ran for a call its body made, and its `LaneCall` status is the one decode.
pub struct HelperRuns;

/// The caller was retired during its call: its callee returned `value` to the call record `call`, which
/// the result lands in before the caller continues after it.
pub struct Retired<V> {
    call: usize,
    value: V,
}

/// The caller continues in the lane at the record `at`.
pub struct Running {
    at: usize,
}

impl<Args> sealed::Sealed for CallerSends<Args> {}
impl sealed::Sealed for CalleeRuns {}
impl sealed::Sealed for HelperRuns {}
impl<V> sealed::Sealed for Retired<V> {}
impl sealed::Sealed for Running {}

impl<Args> Protocol for CallerSends<Args> {}
impl Protocol for CalleeRuns {}
impl Protocol for HelperRuns {}
impl<V> Protocol for Retired<V> {}
impl Protocol for Running {}

impl<Args> Session<CallerSends<Args>> {
    /// The caller's turn of a call made on the lane whose context is `context`.
    pub fn open(context: u64) -> Self {
        Self {
            context,
            state: CallerSends(PhantomData),
        }
    }

    /// Sends the call's arguments: the callee runs next.
    pub fn send_args(self, _args: Args) -> Session<CalleeRuns> {
        Session {
            context: self.context,
            state: CalleeRuns,
        }
    }
}

impl Session<CalleeRuns> {
    /// The callee's completion. `status` and `word` are decoded once, through `LaneStatus`; `returned_pc` is
    /// read only for the outcomes that name a record. The result exists only as the outcome this returns.
    pub fn complete(self, status: u32, word: u64, returned_pc: impl FnOnce() -> u32) -> Outcome {
        CallOutcome::decode(status, word, returned_pc)
    }
}

impl Session<HelperRuns> {
    /// The helper's turn of a call made on the lane whose context is `context`, as its helper ran.
    #[inline]
    pub fn started(context: u64) -> Self {
        Self {
            context,
            state: HelperRuns,
        }
    }

    /// The helper's completion: its `LaneCall` status, decoded once through `helper_outcome`.
    #[inline]
    pub fn complete(self, status: u64) -> HelperOutcome {
        helper_outcome(status)
    }
}

impl<V> Session<Retired<V>> {
    /// The retired caller of a call at record `call`, whose callee returned `value`. Minted only from the
    /// lane's decoded leave, which names the call and its value together.
    pub fn retired(context: u64, call: usize, value: V) -> Self {
        Self {
            context,
            state: Retired { call, value },
        }
    }

    /// Resumes the retired caller: `land` receives the call record and the returned value first, so the
    /// value is in place as the call's result before the caller continues at the record after the call.
    /// This is the only transition out of a retired call; the caller's old record is not reachable otherwise.
    pub fn resume(self, land: impl FnOnce(usize, V)) -> Session<Running> {
        let Retired { call, value } = self.state;
        land(call, value);
        Session {
            context: self.context,
            state: Running { at: call + 1 },
        }
    }
}

impl Session<Running> {
    /// The record the lane continues at.
    pub fn at(&self) -> usize {
        self.state.at
    }
}
