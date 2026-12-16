//! The instructions that test one unit or assertion, choose a branch or repeat units.
use super::*;

/// `Inst::Unit`: one unit that passes `test`.
#[inline(always)]
pub fn unit<M: Machine>(machine: &mut M, test: M::Test, at: At<M>) -> Next<M> {
    let takes = takes_unit(machine, test, at.position);
    if !machine.require(takes) {
        return Step::Fail;
    }
    let after = machine.offset(at.position, 1);
    Step::Continue(at.then_at(after))
}

#[inline(always)]
pub fn assertion<M: Machine>(machine: &mut M, test: AssertionTest, at: At<M>) -> Next<M> {
    let holds = assertion_holds(machine, test, at.position);
    if !machine.require(holds) {
        return Step::Fail;
    }
    Step::Continue(at.next())
}

/// `Inst::Dispatch`: an alternation whose branches begin with known units, one lookup of the
/// unit at the position. The first branch that can begin with it runs, the others kept as
/// choices in order.
#[inline(always)]
pub fn dispatch<M: Machine>(machine: &mut M, table: u32, at: At<M>) -> Next<M> {
    let takes = {
        let length = machine.length();
        machine.before(at.position, length)
    };
    if !machine.require(takes) {
        return Step::Fail;
    }
    let unit = machine.unit_at(at.position);
    machine.dispatch_on(
        unit,
        table,
        #[inline(always)]
        |machine, (first, count)| {
            for index in (first + 1..first + count).rev() {
                let pc = machine.listed(index);
                machine.push_choice(pc, at.position);
            }
            let target = machine.listed(first);
            Step::Continue(at.jump(target))
        },
    )
}

#[inline(always)]
pub fn split<M: Machine>(machine: &mut M, alternative: u32, at: At<M>) -> Next<M> {
    machine.push_choice(alternative, at.position);
    Step::Continue(at.next())
}

/// `Inst::GuardedSplit`: a split whose next body can start only where `guard` admits; the
/// run goes straight to `alternative`, with no choice, elsewhere.
#[inline(always)]
pub fn guarded_split<M: Machine>(
    machine: &mut M,
    alternative: u32,
    guard: Admission<M::Test>,
    at: At<M>,
) -> Next<M> {
    let admitted = admits(machine, guard, at.position);
    machine.choose(
        admitted,
        |machine| split(machine, alternative, at),
        |_| Step::Continue(at.jump(alternative)),
    )
}

/// `min..=max` units read in the direction of `BACK` (false: forward from the position; true:
/// backward, the run ending at the position). Greedy takes the most and keeps a frame to give
/// units back toward the floor (none when `atomic`); lazy takes the fewest and keeps a frame to
/// take more, up to the reach. A backward repeat is never atomic.
#[inline(always)]
pub fn unit_repeat<M: Machine, const BACK: bool>(
    machine: &mut M,
    (test, min, max): (M::Test, u32, u32),
    (greedy, atomic): (bool, bool),
    at: At<M>,
) -> Next<M> {
    let delta = if BACK { -1 } else { 1 };
    let floor = machine.offset(at.position, delta * min as isize);
    let fits = if BACK {
        let least = machine.constant(min as usize);
        let short = machine.before(at.position, least);
        machine.not(short)
    } else {
        let length = machine.length();
        let beyond = machine.before(length, floor);
        machine.not(beyond)
    };
    if !machine.require(fits) {
        return Step::Fail;
    }
    let reach = if BACK {
        machine.reach_back(at.position, max)
    } else {
        machine.ceiling(at.position, max)
    };
    let end = machine.scan_units(test, at.position, delta, if greedy { reach } else { floor });
    let short = precedes::<M, BACK>(machine, end, floor);
    let enough = machine.not(short);
    if !machine.require(enough) {
        return Step::Fail;
    }
    repeat_frame::<M, BACK>(machine, at.pc + 1, (test, greedy && !atomic, greedy), (floor, reach, end));
    Step::Continue(at.then_at(end))
}

/// The choice frame of a repeat that ended at `end`: greedy keeps the units to give back toward
/// `floor`, lazy the units to take more of, up to `reach`. `frame` is (test, give back, greedy).
#[inline(always)]
fn repeat_frame<M: Machine, const BACK: bool>(
    machine: &mut M,
    pc: u32,
    (test, give_back, greedy): (M::Test, bool, bool),
    (floor, reach, end): (M::Pos, M::Pos, M::Pos),
) {
    if give_back {
        let more = precedes::<M, BACK>(machine, floor, end);
        machine.when(more, |machine| {
            if BACK {
                machine.push_greedy_back(pc, floor, end)
            } else {
                machine.push_greedy(pc, floor, end)
            }
        });
    } else if !greedy {
        let more = precedes::<M, BACK>(machine, end, reach);
        machine.when(more, |machine| {
            if BACK {
                machine.push_lazy_back(pc, test, reach, end)
            } else {
                machine.push_lazy(pc, test, reach, end)
            }
        });
    }
}

/// Whether `earlier` is reached before `later` moving in the direction of `BACK`.
#[inline(always)]
fn precedes<M: Machine, const BACK: bool>(
    machine: &mut M,
    earlier: M::Pos,
    later: M::Pos,
) -> M::Flag {
    if BACK {
        machine.before(later, earlier)
    } else {
        machine.before(earlier, later)
    }
}

/// `Inst::Look`: a lookaround whose body ends at `end`, run as the machine runs bodies
/// (`Machine::lookaround`: the interpreter nests it, native code marks the stack so a backtrack
/// to the mark is the body's failure).
#[inline(always)]
pub fn look<M: Machine>(machine: &mut M, look: (bool, u32), at: At<M>) -> Next<M> {
    machine.lookaround(look, at)
}

/// `Inst::LookSucceed`: the lookaround's body matched (`Machine::look_succeed`).
#[inline(always)]
pub fn look_succeed<M: Machine>(machine: &mut M, at: At<M>) -> Next<M> {
    machine.look_succeed(at)
}
