//! `delete base[key]` as a row: the frame's own deletion answers what runs no guest code and
//! changes only a configurable property; any other base, key or property (a non-configurable
//! one, a proxy, an exotic object) is the host's (`HostStepFrame::delete_reference`), which throws by
//! `strict` and the running function's own strictness.

use super::callout::defining;
use super::*;
use crate::staged::Strictness;

/// `delete base[key]` into `destination`: the frame's deletion, else the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step<S: NumericStage + ArenaStage, F: NumericFrame<S>, T: Strictness>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [base, key]: [Register; 2],
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let (base_word, key_word) = (frame.tagged(stage, base), frame.tagged(stage, key));
    stage.call(CallKind::Helper);
    match frame.delete_property(stage, base_word, key_word, T::STRICT, miss) {
        Some((deleted, fact)) => {
            frame.write(stage, destination, deleted, fact);
            Step::Value(deleted)
        }
        None => {
            let answer = frame.delete_reference::<T>(stage, base, key);
            defining(stage, frame, answer, Some(destination))
        }
    }
}
