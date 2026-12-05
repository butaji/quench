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

    /// The end of the run of units from `from` to at most `to` that pass `test`. An ASCII
    /// subject tests each byte by the set's table, resolved once for the run.
    #[inline(always)]
    pub(super) fn run_end<T: Text + ?Sized>(
        &self,
        test: UnitTest,
        text: &T,
        from: usize,
        to: usize,
    ) -> usize {
        let taken = match (test, text.bytes()) {
            (UnitTest::Set(set), Some(bytes)) => {
                // Every set a run scans is a `UnitRepeat`'s (its own, a class run's or an
                // anchored run's), which `Program::compile` gave a byte table.
                let table = self.sets[set as usize].bytes.as_deref();
                debug_assert!(table.is_some());
                // SAFETY: as above, a scanned set has its table.
                let table = unsafe { table.unwrap_unchecked() };
                bytes[from..to]
                    .iter()
                    .position(|unit| !table[usize::from(*unit)])
            }
            (UnitTest::Exact(expected), Some(bytes)) => bytes[from..to]
                .iter()
                .position(|unit| u32::from(*unit) != expected),
            (test, None) => (from..to).position(|index| !self.test(test, text.unit(index))),
        };
        taken.map_or(to, |taken| from + taken)
    }

    /// `run_end` read backward: the start of the run of units that pass `test` ending at
    /// `from`, going down to at most `to` (`to <= from`).
    pub(super) fn run_start_back<T: Text + ?Sized>(
        &self,
        test: UnitTest,
        text: &T,
        from: usize,
        to: usize,
    ) -> usize {
        let kept = match (test, text.bytes()) {
            (UnitTest::Set(set), Some(bytes)) => {
                let table = self.sets[set as usize].bytes.as_deref();
                debug_assert!(table.is_some());
                // SAFETY: a scanned set has its table (`Program::compile`).
                let table = unsafe { table.unwrap_unchecked() };
                bytes[to..from]
                    .iter()
                    .rposition(|unit| !table[usize::from(*unit)])
            }
            (UnitTest::Exact(expected), Some(bytes)) => bytes[to..from]
                .iter()
                .rposition(|unit| u32::from(*unit) != expected),
            (test, None) => (to..from).rposition(|index| !self.test(test, text.unit(index))),
        };
        kept.map_or(to, |failed| to + failed + 1)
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
                        self.next_start(
                            stage.text,
                            self.next_candidate(stage.text, *start),
                            search.last,
                        )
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
