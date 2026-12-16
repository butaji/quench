//! The entry of an inlined frame (the lane's inlined view, N7): the call of a site whose callee
//! the unit linked in place runs no activation push, only the checks that the call is the one
//! inlined and the callee's window fill (`protocol::fill_call`'s contract).

use super::protocol::fill_call;
use super::{Passed, Stage};

use super::value::{Kind, is_kind};

/// The words an inlined call reads: the callee and receiver it holds, and where the passed
/// values lie and the callee's window starts.
#[derive(Clone, Copy)]
pub struct InlinedCallWords<W> {
    pub callee: W,
    pub receiver: W,
    pub arguments: W,
    pub window: W,
}

/// What the unit proved of the inlined frame: the callee's identity bits, the values the call
/// passes and the callee registers its entry fills.
#[derive(Clone, Copy)]
pub struct InlinedFrame {
    pub identity: u64,
    pub passed: u16,
    pub fill: u16,
}

/// The call into an inlined frame: where `words.callee` is the frame's callee and the receiver
/// binds itself (a direct object), the passed values move to the window's first registers and
/// the rest of its entry fill starts `undefined`. Any other call leaves at `miss` before any
/// effect.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_inlined_call_of<S: Stage>(
    stage: &mut S,
    words: InlinedCallWords<S::Word>,
    frame: InlinedFrame,
    miss: S::Miss,
) -> Option<()> {
    let linked = stage.eq_imm(words.callee, frame.identity);
    stage.guard(linked, miss)?;
    let binds = is_kind(stage, words.receiver, Kind::DirectObject);
    stage.guard(binds, miss)?;
    let passed = Passed::Window {
        arguments: words.arguments,
        count: frame.passed,
    };
    fill_call(stage, words.window, &[], passed, frame.fill);
    Some(())
}
