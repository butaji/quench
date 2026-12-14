//! Backtracking: the entries a run leaves for repeats and choices, and how each one resumes.
use super::*;

/// A backtrack entry that offers a way on, as backtracking pops it: each machine keeps its
/// entries its own way (the interpreter as `Frame`s, native code as words), and both resume
/// them here.
#[derive(Clone, Copy)]
pub enum Resumed<P, T> {
    /// A choice: the run continues at `pc` from `position`.
    Choice { pc: u32, position: P },
    /// A greedy repeat before `pc` that ended at `position` and may give units back to `floor`.
    Greedy { pc: u32, floor: P, position: P },
    /// A lazy repeat before `pc` that ended at `position` and may take units of `test` up to
    /// `ceiling`.
    Lazy {
        pc: u32,
        test: T,
        ceiling: P,
        position: P,
    },
    /// `Greedy` of a backward repeat, which gives units back up to `ceiling`.
    GreedyBack { pc: u32, ceiling: P, position: P },
    /// `Lazy` of a backward repeat, which takes units down to `floor`.
    LazyBack {
        pc: u32,
        test: T,
        floor: P,
        position: P,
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
            floor,
            position,
        } => {
            let follower = machine.follower(pc);
            give_back(machine, pc, follower, (floor, position))
        }
        Resumed::Lazy {
            pc,
            test,
            ceiling,
            position,
        } => take_more(machine, pc, test, (ceiling, position)),
        Resumed::GreedyBack {
            pc,
            ceiling,
            position,
        } => give_back_back(machine, pc, (ceiling, position)),
        Resumed::LazyBack {
            pc,
            test,
            floor,
            position,
        } => take_more_back(machine, pc, test, (floor, position)),
    }
}

/// Backtracking a greedy repeat before `pc` that ended at `position`: it gives back a unit and
/// stays while it can give back more. Where the next instruction takes one unit by `follower`,
/// the units it refuses fail at once, so the repeat gives back down to the last unit it takes,
/// which it takes, failing where none down to `floor` does.
#[inline(always)]
pub fn give_back<M: Machine>(
    machine: &mut M,
    pc: u32,
    follower: Option<M::Test>,
    (floor, position): (M::Pos, M::Pos),
) -> Next<M> {
    let Some(test) = follower else {
        let at = machine.offset(position, -1);
        let more = machine.before(floor, at);
        machine.when(more, |machine| machine.keep_greedy(pc, floor, at));
        return Step::Continue(Cursor::at(pc, at));
    };
    let (found, at) = last_passing(machine, test, floor, position);
    if !machine.require(found) {
        return Step::Fail;
    }
    let more = machine.before(floor, at);
    machine.when(more, |machine| machine.keep_greedy(pc, floor, at));
    // The follower takes the unit at `at`: on past it.
    let after = machine.offset(at, 1);
    Step::Continue(Cursor::at(pc + 1, after))
}

/// Backtracking a lazy repeat before `pc` that ended at `position`: it takes one more unit
/// where `test` passes, and stays below `ceiling`.
#[inline(always)]
pub fn take_more<M: Machine>(
    machine: &mut M,
    pc: u32,
    test: M::Test,
    (ceiling, position): (M::Pos, M::Pos),
) -> Next<M> {
    let unit = machine.unit_at(position);
    let passes = machine.passes(unit, test);
    if !machine.require(passes) {
        return Step::Fail;
    }
    let at = machine.offset(position, 1);
    let more = machine.before(at, ceiling);
    machine.when(more, |machine| machine.keep_lazy(pc, test, ceiling, at));
    Step::Continue(Cursor::at(pc, at))
}
