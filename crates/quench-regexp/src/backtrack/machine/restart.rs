//! The restart of a native search: the next start a run from a failed start moves on to, found
//! once over a `Machine`, so the emitter, the stencil and any other stage agree on the start. The
//! loop is `scan_while`, the stage's own loop, which an emitting stage makes a block.
use super::super::{Inst, UnitTest};
use super::*;

/// The facts a restart reads from the plan (`NativePlan`, `NativeRestarts`).
#[derive(Clone, Copy)]
pub struct Restarts<L> {
    /// The admission a start must meet; `None` where every start is tried.
    pub admission: Option<Admission<UnitTest>>,
    /// The test of the leading atomic repeat whose units a failed start skips
    /// (`Program::next_candidate`).
    pub skip: Option<UnitTest>,
    /// The assertions a start must hold before it runs: the program's leading assertions where
    /// the restart checks them (`leading_asserts`), none where the run evaluates them itself.
    pub leading: L,
}

/// The assertions at the entry of the program: the `Inst::Assert`s from `entry` on, in order.
pub fn leading_asserts(insts: &[Inst], entry: u32) -> impl Iterator<Item = AssertionTest> + Clone + '_ {
    let rest = insts.get(entry as usize..).unwrap_or(&[]);
    rest.iter()
        .map_while(|inst| match inst {
            Inst::Assert(test) => Some(*test),
            _ => None,
        })
}

/// The first start after `failed` that a search tries, up to `last`: past the units its leading
/// repeat takes, then the first start the admission admits and the leading assertions hold at.
/// Returns whether such a start is at or before `last`, and the start, or where the scan
/// stopped past `last`.
#[inline(always)]
pub fn next_restart<M: Machine<Test = UnitTest>>(
    machine: &mut M,
    failed: M::Pos,
    last: M::Pos,
    restarts: Restarts<impl Iterator<Item = AssertionTest> + Clone>,
) -> (M::Flag, M::Pos) {
    let from = match restarts.skip {
        Some(test) => {
            let length = machine.length();
            machine.scan_units(test, failed, 1, length)
        }
        None => failed,
    };
    let one = machine.constant(1);
    let first = machine.plus(from, one);
    let start = machine.scan_while(first, 1, |machine, at| {
        let within = at_most(machine, at, last);
        let holds = starts_at(machine, at, within, &restarts);
        machine.guarded(within, |machine| machine.not(holds))
    });
    (at_most(machine, start, last), start)
}

/// Whether a start at `at` is one a search tries, given `within` (that it is at or before the
/// last start): the admission admits it and the leading assertions hold there.
#[inline(always)]
fn starts_at<M: Machine<Test = UnitTest>>(
    machine: &mut M,
    at: M::Pos,
    within: M::Flag,
    restarts: &Restarts<impl Iterator<Item = AssertionTest> + Clone>,
) -> M::Flag {
    let admitted = match restarts.admission {
        Some(admission) => machine.guarded(within, |machine| admits(machine, admission, at)),
        None => within,
    };
    restarts.leading.clone().fold(admitted, |held, test| {
        machine.guarded(held, |machine| assertion_holds(machine, test, at))
    })
}

/// Whether `at` is at or before `last`.
#[inline(always)]
fn at_most<M: MatchStage>(machine: &mut M, at: M::Pos, last: M::Pos) -> M::Flag {
    let past = machine.before(last, at);
    machine.not(past)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backtrack::Assertion;

    #[test]
    fn restart_replays_only_the_assertion_prefix_from_entry() {
        let check = |assertion| Inst::Assert(AssertionTest {
            assertion,
            multiline: true,
            word_ignore_case: false,
        });
        let program = [Inst::Match, check(Assertion::Start), check(Assertion::Boundary),
            Inst::Match, check(Assertion::End)];
        let leading = leading_asserts(&program, 1);
        assert_eq!(leading.clone().count(), 2);
        let mut tests = leading.map(|test| test.assertion);
        assert!(matches!(tests.next(), Some(Assertion::Start)));
        assert!(matches!(tests.next(), Some(Assertion::Boundary)));
        assert!(tests.next().is_none());
        for entry in [0, 3, 5, u32::MAX] {
            assert_eq!(leading_asserts(&program, entry).count(), 0);
        }
    }
}
