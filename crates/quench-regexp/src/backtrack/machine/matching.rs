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

/// `min..=max` units: greedy takes the most and keeps a frame to give units back (none when
/// `atomic`), lazy takes the fewest and keeps a frame to take more.
#[inline(always)]
pub fn unit_repeat<M: Machine>(
    machine: &mut M,
    (test, min, max): (M::Test, u32, u32),
    (greedy, atomic): (bool, bool),
    at: At<M>,
) -> Next<M> {
    let ceiling = machine.ceiling(at.position, max);
    let floor = machine.offset(at.position, min as isize);
    let length = machine.length();
    let beyond = machine.before(length, floor);
    let fits = machine.not(beyond);
    if !machine.require(fits) {
        return Step::Fail;
    }
    let end = taken_end(machine, test, at.position, if greedy { ceiling } else { floor });
    let short = machine.before(end, floor);
    let enough = machine.not(short);
    if !machine.require(enough) {
        return Step::Fail;
    }
    let pc = at.pc + 1;
    if greedy && !atomic {
        let more = machine.before(floor, end);
        machine.when(more, |machine| machine.push_greedy(pc, floor, end));
    } else if !greedy {
        let more = machine.before(end, ceiling);
        machine.when(more, |machine| machine.push_lazy(pc, test, ceiling, end));
    }
    Step::Continue(at.then_at(end))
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
