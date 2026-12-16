//! Composite call row of the callback call family (call protocol v2): composed from the staged
//! protocol rows (`protocol`), Stage-generic, no alloc or std, so every tier runs the same rows.
//!
//! A callback is a native calling back into script from the lane: a native's `call_value` run
//! frameless (`Vm::lane_native_callback`, `lane_deferred_callback`), a prepared loop's call
//! (`Vm::call_prepared_lane`, a sort comparator's), and an array callback method's per-element
//! activation (`array_steps`, `Completion::ArrayStep`). Its callee, receiver binding and window
//! shape are proved once per shape (`PreparedShape`), so a call is made of:
//!
//! - admission: the record count below the limit and the values' room (`admit_callback`);
//! - the record push, which stays the tier's (the interpreter copies the shape's record);
//! - the window: the passed words in the parameter registers, the rest undefined, and, for a
//!   shape that keeps them, every passed word again past the registers (`fill_callback`,
//!   `fill_callback_words`);
//! - the context words below register 0: `this`, `env`, `capture` (`protocol::write_context`).
//!
//! The completion (`Completion::ReturnsToNative`, `ArrayStep`) reads the record, which only the
//! interpreter lays out, so it stays the tier's (`completions::lane_complete_native_callback`).

use super::call::admit_room;
use super::call_keeping::{KeepingWindow, fill_passed};
use super::concrete_projection::concrete_projection;
use super::protocol::fill_call;
use super::region::Region;
use super::{Passed, Stage, word_offset};
use crate::bytecode::Register;

/// The window layout of a callback shape (`PreparedEntry`): `registers` words, the first `passed`
/// of which take the first passed words; a shape that `keeps` writes all `argc` passed words again
/// from register `registers` on (a forwarded `arguments`, a sloppy body's legacy reflection).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallbackWindow {
    pub registers: u16,
    pub passed: u16,
    pub argc: u16,
    pub keeps: bool,
}

/// Continues where one more record fits: `count`, the records the lane holds (its plain frames
/// counted), is below `limit` (`LaneStack::activation_limit`). Reads and writes no memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_depth<S: Stage>(
    stage: &mut S,
    count: S::Word,
    limit: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let below = stage.ult(count, limit);
    stage.guard(below, miss)
}

concrete_projection!(
    /// `admit_depth` on machine words, for the interpreter's re-entry of an array step's activation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_below(count: u64, limit: u64) -> bool => admit_depth, admitted
);

/// A callback's admission: one more record (`admit_depth`) and `needed` words of the `free` the
/// values stack keeps (`call::admit_room`). Reads and writes no memory; leaves at `miss`, having
/// changed nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_callback<S: Stage>(
    stage: &mut S,
    count: S::Word,
    limit: S::Word,
    free: S::Word,
    needed: S::Word,
    miss: S::Miss,
) -> Option<()> {
    admit_depth(stage, count, limit, miss)?;
    admit_room(stage, free, needed, miss)
}

concrete_projection!(
    /// `admit_callback` on machine words (`lane_admit_prepared`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_admit_callback(count: u64, limit: u64, free: u64, needed: u64) -> bool => admit_callback, admitted
);

/// A callback's window at `window`, its passed words at `arguments`: registers
/// `0..window.registers` written (the first `passed` from `arguments`, the rest undefined), then,
/// for a shape that keeps them, registers `registers..registers + argc` from `arguments` again.
/// Reads `arguments[0..argc]`. A callback's window is `call_keeping::fill_passed` of the keeping
/// window it describes, with `passed` parameters and no rest register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn fill_callback<S: Stage>(
    stage: &mut S,
    window: S::Word,
    arguments: S::Word,
    shape: CallbackWindow,
) {
    let keeping = KeepingWindow {
        registers: shape.registers,
        params: shape.passed,
        keeps: shape.keeps,
        gathers: false,
    };
    fill_passed(stage, window, arguments, shape.argc, keeping);
}

/// `fill_callback` of words the tier holds rather than memory (an array step's element, index and
/// array, after a reducer's accumulator): `N == shape.argc`. Writes the same registers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn fill_callback_words<S: Stage, const N: usize>(
    stage: &mut S,
    window: S::Word,
    words: [S::Word; N],
    shape: CallbackWindow,
) {
    debug_assert_eq!(usize::from(shape.argc), N);
    fill_call(
        stage,
        window,
        &[],
        Passed::Window {
            arguments: window,
            count: 0,
        },
        shape.registers,
    );
    let at = Region::Frame.mutable();
    for (k, word) in words.into_iter().enumerate() {
        if k < usize::from(shape.passed) {
            stage.store_u64(at, window, word_offset(Register::from_raw(k as u16)), word);
        }
    }
    if shape.keeps {
        for (k, word) in words.into_iter().enumerate() {
            stage.store_u64(at, window, word_offset(Register::from_raw(shape.registers + k as u16)), word);
        }
    }
}

#[cfg(test)]
mod tests;

/// A tier's primitives of an array step whose callback returned (`step_callback_returned_of`): the
/// heap side (the result applied, the next element entered, the iteration finished) stays the tier's.
pub trait CallbackReturned<S: Stage> {
    type Out;
    /// The method the step runs.
    fn kind(&self) -> super::array_iteration::Kind;
    /// The callback's `result` applied as the kind applies it (`apply`): the method's answer where it
    /// ends the method.
    fn apply(&mut self, stage: &mut S, result: S::Word) -> Option<S::Word>;
    /// The activation count and limit the callback's next entry is admitted under.
    fn depth(&mut self, stage: &mut S) -> (S::Word, S::Word);
    /// The callback entered for the iteration's next present element; `None` where it has none.
    fn again(&mut self, stage: &mut S) -> Option<Self::Out>;
    /// The iteration finished in the callback's caller with the answer the result applied, if any.
    fn finish(&mut self, stage: &mut S, applied: Option<S::Word>) -> Self::Out;
}

/// The step of an array callback method whose callback returned `result`: the result applied where
/// the kind reads it (`applies_results`); then, unless that ended the method, the callback entered
/// again for the next element where the activation limit admits one more record
/// (`call_callback::admit_depth`, left at `miss`); else the iteration finished.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_callback_returned_of<S: Stage, R: CallbackReturned<S>>(
    stage: &mut S,
    call: &mut R,
    result: S::Word,
    miss: S::Miss,
) -> R::Out {
    let applied = if super::array_iteration::applies_results(call.kind()) {
        call.apply(stage, result)
    } else {
        None
    };
    if applied.is_none() {
        let (count, limit) = call.depth(stage);
        if admit_depth(stage, count, limit, miss).is_some()
            && let Some(entered) = call.again(stage)
        {
            return entered;
        }
    }
    call.finish(stage, applied)
}
