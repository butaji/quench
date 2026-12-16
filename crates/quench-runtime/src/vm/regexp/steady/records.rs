//! The search arithmetic of steady RegExp calls: where a search starts from `lastIndex`
//! (`ExecStart`), the `lastIndex` a search stores (`exec_finish`), and what a steady call
//! records of its match (`SteadyMatch`).
use super::*;

/// What RegExpBuiltinExec's steps 2-12 read of a RegExp's flags and `lastIndex` before it
/// searches: whether the regexp is global or sticky (`stateful`, so its `lastIndex` is read
/// and stored), whether it is sticky, and where the search starts.
#[derive(Clone, Copy)]
pub(in crate::vm::regexp) struct ExecStart {
    pub(in crate::vm::regexp) stateful: bool,
    pub(in crate::vm::regexp) sticky: bool,
    pub(in crate::vm::regexp) start: usize,
}

/// `exec_start` of an integer `lastIndex`: the same meaning, with `ToLength` of an int32 its
/// value clamped at 0, no conversion through a Number.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::vm::regexp) fn exec_start_int(flags: RegExpFlags, last_index: i32) -> ExecStart {
    exec_start_from(flags, || usize::try_from(last_index).unwrap_or(0))
}

/// The search start of a RegExp of `flags` from its `lastIndex` Number `last_index`: `ToLength`
/// of it where stateful, else 0 (steps 2-12 of RegExpBuiltinExec).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::vm::regexp) fn exec_start(flags: RegExpFlags, last_index: f64) -> ExecStart {
    exec_start_from(flags, || crate::units::to_length(last_index))
}

/// `exec_start` with `to_length`, the `ToLength` of `lastIndex`, read only where stateful.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn exec_start_from(flags: RegExpFlags, to_length: impl FnOnce() -> usize) -> ExecStart {
    let stateful = flags.contains(RegExpFlags::GLOBAL) || flags.contains(RegExpFlags::STICKY);
    ExecStart {
        stateful,
        sticky: flags.contains(RegExpFlags::STICKY),
        start: if stateful { to_length() } else { 0 },
    }
}

/// The `lastIndex` RegExpBuiltinExec stores after a match ending at `matched_end`, or after a
/// failure (`None`): a global or sticky regexp's new index, the end or 0; none otherwise. The
/// caller stores it where its slot is known.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::vm::regexp) fn exec_finish(
    stateful: bool,
    matched_end: Option<usize>,
) -> Option<usize> {
    stateful.then(|| matched_end.unwrap_or(0))
}

/// Whether a search reads the captures of its match: every search but a steady call that
/// observes none (`SteadyMatch::captures`), and a search with no steady call.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::vm::regexp) fn captures_read(steady: Option<SteadyMatch>) -> bool {
    steady.is_none_or(|steady| steady.captures)
}

/// What a steady call knows of its match (`regexp_match_from`): the slot of the RegExp's
/// own writable data `lastIndex`, which no method cache observes a store to; whether the
/// prefilter already admitted the search (`Prefilter::Admits`); and whether anything reads
/// the match's captures.
#[derive(Clone, Copy)]
pub(in crate::vm::regexp) struct SteadyMatch {
    pub(in crate::vm::regexp) slot: usize,
    pub(in crate::vm::regexp) prefiltered: bool,
    pub(in crate::vm::regexp) captures: bool,
}
