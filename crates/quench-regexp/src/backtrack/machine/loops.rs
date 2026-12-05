//! The instructions of loops: counters, iteration starts and the empty-iteration check.
use super::*;

#[inline(always)]
pub fn loop_init<M: Machine>(machine: &mut M, counter: u32, at: At<M>) -> Next<M> {
    let zero = machine.constant(0);
    set(machine, counter, zero);
    Step::Continue(at.next())
}

/// A quantifier's decision before an iteration of its body: enter below the minimum, leave at
/// the maximum, else choose by greediness with the other way kept as a choice.
#[inline(always)]
pub fn loop_head<M: Machine>(
    machine: &mut M,
    (counter, min, max): (u32, u32, u32),
    (greedy, exit): (bool, u32),
    at: At<M>,
) -> Next<M> {
    let count = machine.load(counter);
    let (enter, leave) = (at.next(), at.jump(exit));
    let minimum = machine.constant(min as usize);
    let below = machine.before(count, minimum);
    let decide = move |machine: &mut M| {
        let (taken, kept) = if greedy {
            (enter, leave)
        } else {
            (leave, enter)
        };
        machine.push_choice(kept.pc, at.position);
        Step::Continue(taken)
    };
    machine.choose(
        below,
        |_| Step::Continue(enter),
        |machine| {
            if max == UNBOUNDED {
                return decide(machine);
            }
            let maximum = machine.constant(max as usize);
            let room = machine.before(count, maximum);
            machine.choose(room, decide, |_| Step::Continue(leave))
        },
    )
}

#[inline(always)]
pub fn loop_iterate<M: Machine>(machine: &mut M, start: u32, at: At<M>) -> Next<M> {
    set(machine, start, at.position);
    Step::Continue(at.next())
}

/// The end of an optional atom's one iteration: it fails having consumed nothing.
#[inline(always)]
pub fn empty_check<M: Machine>(machine: &mut M, start: u32, at: At<M>) -> Next<M> {
    let began = machine.load(start);
    let same = machine.equal(at.position, began);
    let moved = machine.not(same);
    if !machine.require(moved) {
        return Step::Fail;
    }
    Step::Continue(at.next())
}

/// RepeatMatcher's continuation: once the minimum is met, an iteration that consumed nothing
/// fails.
#[inline(always)]
pub fn loop_tail<M: Machine>(
    machine: &mut M,
    (counter, start, min, head): (u32, u32, u32, u32),
    at: At<M>,
) -> Next<M> {
    let count = machine.load(counter);
    // A body that cannot match empty keeps no start and needs no empty check.
    if start != NO_START {
        let minimum = machine.constant(min as usize);
        let short = machine.before(count, minimum);
        let enough = machine.not(short);
        let empty = machine.guarded(enough, |machine| {
            let began = machine.load(start);
            machine.equal(at.position, began)
        });
        let accepted = machine.not(empty);
        if !machine.require(accepted) {
            return Step::Fail;
        }
    }
    let next = machine.offset(count, 1);
    set(machine, counter, next);
    Step::Continue(at.jump(head))
}
