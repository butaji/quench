//! The interpreter's run of a program: unit runs over the subject, and the loop that steps instructions and backtracks.
use super::*;

impl Program {
    #[inline(always)]
    pub(super) fn test(&self, test: UnitTest, value: u32) -> bool {
        match test {
            UnitTest::Exact(expected) => value == expected,
            UnitTest::Set(set) => self.sets[set as usize].contains(value),
        }
    }

    /// The run of units that pass `test` from `from` toward `to`: forward (`BACK` false) to at
    /// most `to`, or backward (`to <= from`) down to at most `to`, giving the position where the
    /// first unit that fails stops it, or `to`. Read backward, the run starts just past that unit.
    /// An ASCII subject tests each byte by the set's table, resolved once for the run.
    #[inline(always)]
    pub(super) fn run_end<const BACK: bool, T: Text + ?Sized>(
        &self,
        test: UnitTest,
        text: &T,
        from: usize,
        to: usize,
    ) -> usize {
        let (low, high) = if BACK { (to, from) } else { (from, to) };
        let failed = match (test, text.bytes()) {
            (UnitTest::Set(set), Some(bytes)) => {
                let table = &self.sets[set as usize].table;
                failing_index::<BACK, _, _>(bytes[low..high].iter(), |unit| !table.contains(*unit))
            }
            (UnitTest::Exact(expected), Some(bytes)) => {
                failing_index::<BACK, _, _>(bytes[low..high].iter(), |unit| {
                    u32::from(*unit) != expected
                })
            }
            (test, None) => {
                failing_index::<BACK, _, _>(low..high, |index| !self.test(test, text.unit(index)))
            }
        };
        failed.map_or(to, |index| low + index + usize::from(BACK))
    }

    /// Runs from `pc` at `position` until a `Match` or `LookSucceed`, whose position it
    /// returns, or until backtracking reaches the run's barrier. Each instruction's meaning is
    /// `specialize::step` on the `Concrete` stage.
    pub(super) fn run<T: Text + ?Sized>(
        &self,
        text: &T,
        (pc, mut start, position): (u32, usize, usize),
        search: Option<Search>,
        registers: &mut [usize],
        stack: &mut Vec<Frame>,
    ) -> Option<(usize, usize)> {
        let mut stage = Concrete {
            program: self,
            text,
            registers,
            stack,
        };
        let mut at = Cursor::at(pc, position);
        loop {
            match step(&mut stage, self.instructions[at.pc as usize], at) {
                Step::Continue(next) => at = next,
                Step::Accept => return Some((start, at.position)),
                Step::Fail => at = self.resume(&mut stage, search, &mut start)?,
                // SAFETY: only an emitting machine branches; `Concrete::choose` returns an arm's step.
                Step::Branched => unsafe { std::hint::unreachable_unchecked() },
            }
        }
    }

    /// Backtracks to the latest choice of this run (`specialize::replay`): at the run's barrier
    /// a search moves on to its next start while a run of a body fails.
    fn resume<T: Text + ?Sized>(
        &self,
        stage: &mut Concrete<'_, T>,
        search: Option<Search>,
        start: &mut usize,
    ) -> Option<Cursor> {
        loop {
            match replay(stage) {
                Replay::Undone => {}
                Replay::Resume(at) => return Some(at),
                Replay::Exhausted => {
                    if stage.stack.capacity() >= MAXIMUM_STACK_FRAMES && EXHAUSTED.get() {
                        return None;
                    }
                    let next = search.and_then(|search| {
                        self.next_after_failure(stage.text, *start, search.last)
                    })?;
                    stage.stack.push(Frame::Barrier);
                    *start = next;
                    let (pc, position) = self.entry(stage.text, next);
                    return Some(Cursor::at(pc, position));
                }
            }
        }
    }
}

/// The index, counted from the front, of the first unit that fails `fails`, or of the last one
/// where `BACK` (read from the back).
#[inline(always)]
fn failing_index<const BACK: bool, I, F>(mut units: I, fails: F) -> Option<usize>
where
    I: DoubleEndedIterator + ExactSizeIterator,
    F: FnMut(I::Item) -> bool,
{
    if BACK {
        units.rposition(fails)
    } else {
        units.position(fails)
    }
}
