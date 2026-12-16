//! Backtracking: the entries a run leaves for repeats and choices, and how each one resumes.
use super::*;

/// A backtrack entry that offers a way on, as backtracking pops it: each machine keeps its
/// entries its own way (the interpreter as `Frame`s, native code as words), and both resume
/// them here. A repeat's direction is data: `back` marks a repeat of a lookbehind body, whose
/// `bound` is the ceiling it gives units back up to (greedy) or the floor it takes units down
/// to (lazy), where a forward repeat's `bound` is the floor or the ceiling.
#[derive(Clone, Copy)]
pub enum Resumed<P, T> {
    /// A choice: the run continues at `pc` from `position`.
    Choice { pc: u32, position: P },
    /// A greedy repeat before `pc` that ended at `position` and may give units back to `bound`.
    Greedy {
        pc: u32,
        bound: P,
        position: P,
        back: bool,
    },
    /// A lazy repeat before `pc` that ended at `position` and may take units of `test` up to
    /// `bound`.
    Lazy {
        pc: u32,
        test: T,
        bound: P,
        position: P,
        back: bool,
    },
}

/// Backtracking to `entry`: where the run goes on, or `Step::Fail` where the repeat it names
/// cannot give or take another unit. A repeat that still can stays on the stack.
#[inline(always)]
pub fn resume<M: Machine>(machine: &mut M, entry: Resumed<M::Pos, M::Test>) -> Next<M> {
    match entry {
        Resumed::Choice { pc, position } => Step::Continue(Cursor::at(pc, position)),
        Resumed::Greedy {
            pc,
            bound,
            position,
            back,
        } => {
            let follower = if back { None } else { machine.follower(pc) };
            give_back(machine, pc, follower, (bound, position), back)
        }
        Resumed::Lazy {
            pc,
            test,
            bound,
            position,
            back,
        } => take_more(machine, pc, test, (bound, position), back),
    }
}

/// Backtracking a greedy repeat before `pc` that ended at `position`: it gives back a unit and
/// stays while it can give back more. Where the next instruction takes one unit by `follower`,
/// the units it refuses fail at once, so the repeat gives back down to the last unit it takes,
/// which it takes, failing where none down to `bound` does. A backward repeat (`back`) gives
/// units back toward `bound` from the other side, and has no follower.
#[inline(always)]
pub fn give_back<M: Machine>(
    machine: &mut M,
    pc: u32,
    follower: Option<M::Test>,
    (bound, position): (M::Pos, M::Pos),
    back: bool,
) -> Next<M> {
    let Some(test) = follower else {
        let at = machine.offset(position, if back { 1 } else { -1 });
        let more = if back {
            machine.before(at, bound)
        } else {
            machine.before(bound, at)
        };
        machine.when(more, |machine| {
            if back {
                machine.keep_greedy_back(pc, bound, at)
            } else {
                machine.keep_greedy(pc, bound, at)
            }
        });
        return Step::Continue(Cursor::at(pc, at));
    };
    let (found, at) = last_passing(machine, test, bound, position);
    if !machine.require(found) {
        return Step::Fail;
    }
    let more = machine.before(bound, at);
    machine.when(more, |machine| machine.keep_greedy(pc, bound, at));
    // The follower takes the unit at `at`: on past it.
    let after = machine.offset(at, 1);
    Step::Continue(Cursor::at(pc + 1, after))
}

/// Backtracking a lazy repeat before `pc` that ended at `position`: it takes one more unit
/// where `test` passes, and stays below `bound` (above it, for a backward repeat, which takes
/// the unit before `position`).
#[inline(always)]
pub fn take_more<M: Machine>(
    machine: &mut M,
    pc: u32,
    test: M::Test,
    (bound, position): (M::Pos, M::Pos),
    back: bool,
) -> Next<M> {
    let at = machine.offset(position, if back { -1 } else { 1 });
    let unit = machine.unit_at(if back { at } else { position });
    let passes = machine.passes(unit, test);
    if !machine.require(passes) {
        return Step::Fail;
    }
    let more = if back {
        machine.before(bound, at)
    } else {
        machine.before(at, bound)
    };
    machine.when(more, |machine| {
        if back {
            machine.keep_lazy_back(pc, test, bound, at)
        } else {
            machine.keep_lazy(pc, test, bound, at)
        }
    });
    Step::Continue(Cursor::at(pc, at))
}
