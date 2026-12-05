//! The registers and stack a search runs in, shared by every program on a thread.
use super::{
    ASCII_UNITS, AsciiTable, AssertionTest, EXHAUSTED, Found, Frame, Inst, MAXIMUM_STACK_FRAMES,
    MatchSet, Program, Search, StartRanges, Text, UNBOUNDED, UNSET, UnitTest, ascii_table,
};
use crate::Assertion;
use std::cell::Cell;
use std::ops::Range;

/// Registers and stack reused across searches.
#[derive(Default)]
struct Workspace {
    registers: Vec<usize>,
    stack: Vec<Frame>,
    /// The frames of a native search (`Program::run_native`).
    native_stack: Vec<usize>,
    /// A captures vector handed back (`recycle_captures`) for the next match's captures.
    spare: Vec<Option<Range<usize>>>,
}

thread_local! {
    /// The registers and stack of the running search, parked here between searches. A search
    /// never starts another, so every program on a thread shares one workspace, sized by the
    /// largest search so far. A plain pointer, as a `RefCell<Vec>` pays a lazy-destructor
    /// state check and a borrow flag on each of a regexp benchmark's millions of searches.
    static WORKSPACE: Cell<Option<std::ptr::NonNull<Workspace>>> = const { Cell::new(None) };
}

/// The thread's parked workspace, or a new one where none is parked (the first search, or a
/// search started inside a search).
#[inline(always)]
fn take_workspace() -> Box<Workspace> {
    match WORKSPACE.get() {
        // SAFETY: a parked pointer came from `Box::into_raw` in `return_workspace`, and
        // taking it leaves `None`, so this box is its only owner.
        Some(parked) => {
            WORKSPACE.set(None);
            unsafe { Box::from_raw(parked.as_ptr()) }
        }
        None => Box::default(),
    }
}

#[inline(always)]
fn return_workspace(workspace: Box<Workspace>) {
    // A workspace already parked (a nested search finished first) is dropped.
    if WORKSPACE.get().is_none() {
        WORKSPACE.set(std::ptr::NonNull::new(Box::into_raw(workspace)));
    }
}

/// Hands a match's captures vector back to the thread's parked workspace, whose next match
/// with captures fills it in place of a new allocation (an exec whose legacy statics replace
/// the last match's: one vector per match, allocated and freed, was 15% of a capture-heavy
/// exec's search).
pub(crate) fn recycle_captures(captures: Vec<Option<Range<usize>>>) {
    if let Some(parked) = WORKSPACE.get() {
        // SAFETY: a parked workspace is owned by the slot and nothing borrows it between
        // searches; this thread is not inside a search that took it.
        let workspace = unsafe { &mut *parked.as_ptr() };
        if workspace.spare.capacity() < captures.capacity() {
            workspace.spare = captures;
        }
    }
}

impl Program {
    /// The run of `search` from `start` in the thread's workspace, with the captures of a
    /// match built from its registers by `captures`.
    #[inline(always)]
    pub(super) fn run_in_workspace<T: Text + ?Sized>(
        &self,
        text: &T,
        start: usize,
        search: Search,
        captures: impl FnOnce(&[usize], &mut Vec<Option<Range<usize>>>) -> Vec<Option<Range<usize>>>,
    ) -> Option<Found> {
        let mut workspace = take_workspace();
        let found = self.run_in(&mut workspace, text, start, search, captures);
        return_workspace(workspace);
        found
    }

    /// `run_in_workspace` in a workspace the caller holds. The registers hold `UNSET`
    /// between runs, so only a larger program grows them, and each run resets them after.
    #[inline(always)]
    fn run_in<T: Text + ?Sized>(
        &self,
        workspace: &mut Workspace,
        text: &T,
        start: usize,
        search: Search,
        captures: impl FnOnce(&[usize], &mut Vec<Option<Range<usize>>>) -> Vec<Option<Range<usize>>>,
    ) -> Option<Found> {
        let Workspace {
            registers,
            stack,
            native_stack,
            spare,
        } = workspace;
        if registers.len() < self.register_count {
            registers.resize(self.register_count, UNSET);
        }
        let registers = &mut registers[..self.register_count];
        let ran = match self.run_native(text, start, search, registers, native_stack) {
            Some(ran) => ran,
            None => self.run_interpreted(text, start, search, registers, stack)?,
        };
        let found = ran.map(|(start, end)| Found {
            start,
            end,
            captures: captures(registers, spare),
        });
        registers.fill(UNSET);
        found
    }

    /// The interpreter's run from `start`, where native code gave no answer. `None` where the
    /// stack is exhausted: no answer is kept, so the stack is dropped and the registers reset.
    #[cold]
    #[inline(never)]
    fn run_interpreted<T: Text + ?Sized>(
        &self,
        text: &T,
        start: usize,
        search: Search,
        registers: &mut [usize],
        stack: &mut Vec<Frame>,
    ) -> Option<Option<(usize, usize)>> {
        stack.clear();
        stack.push(Frame::Barrier);
        let (pc, position) = self.entry(text, start);
        let ran = self.run(text, (pc, start, position), Some(search), registers, stack);
        if stack.capacity() >= MAXIMUM_STACK_FRAMES && EXHAUSTED.get() {
            *stack = Vec::new();
            registers.fill(UNSET);
            return None;
        }
        Some(ran)
    }

    fn is_class_run(&self) -> bool {
        self.class_run.is_some()
    }

    /// The bounds of each match of a scan from `first`, in order, passed to `found`: each
    /// search starts where the one before ended, one unit on from an empty match. Every
    /// search runs in one workspace, taken once; a literal or class-run pattern needs none.
    pub(crate) fn find_all_bounds<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
        mut found: impl FnMut(Range<usize>),
    ) {
        if let (Some(run), Some(bytes)) = (self.class_run.as_deref(), text.bytes()) {
            if bytes.len() < SHORT_RUN_SUBJECT {
                return run.each_run(bytes, first, found);
            }
        }
        let mut workspace = ((self.literal_length.is_none() && !self.is_class_run())
            || text.bytes().is_none())
        .then(take_workspace);
        let mut at = first;
        loop {
            let range = match &mut workspace {
                Some(workspace) => self.run_start(text, at, false).and_then(|(start, search)| {
                    self.run_in(workspace, text, start, search, |_, _| Vec::new())
                        .map(|found| found.start..found.end)
                }),
                None => self.find_bounds(text, at, false),
            };
            let Some(range) = range else { break };
            at = if range.is_empty() {
                range.end + 1
            } else {
                range.end
            };
            found(range);
        }
        if let Some(workspace) = workspace {
            return_workspace(workspace);
        }
    }
}

/// A program that is one greedy repeat of a unit, at least once and with no maximum, and
/// nothing else (`\\s+`): an ASCII subject's matches are its maximal runs of such units
/// (`Program::class_run_found`, `Program::class_runs`), with no run of the program.
pub(super) struct ClassRun {
    test: UnitTest,
    /// The ASCII units that pass `test`, for a scan of a short subject.
    table: AsciiTable,
    /// The passing units as byte ranges, where there are few, for a block scan.
    ranges: Option<StartRanges>,
}

/// The subjects shorter than this are scanned for runs unit by unit, in one pass: the block
/// scan's set-up costs more than the table test of this many units.
const SHORT_RUN_SUBJECT: usize = 64;

/// A program that is one greedy or lazy repeat of a unit, at least `min` times with no maximum,
/// between a start and an end assertion that no line terminator moves (`^\\d+$`), and nothing
/// else: over an ASCII subject it matches the whole subject or nothing
/// (`Program::anchored_run_found`).
pub(super) struct AnchoredRun {
    test: UnitTest,
    min: u32,
}

pub(super) fn anchored_run_of(instructions: &[Inst], capture_count: usize) -> Option<AnchoredRun> {
    let [
        Inst::Assert(start),
        Inst::UnitRepeat {
            test,
            min,
            max: UNBOUNDED,
            ..
        },
        Inst::Assert(end),
        Inst::Match,
    ] = instructions
    else {
        return None;
    };
    let fixed = |test: &AssertionTest| {
        !test.multiline
            || matches!(
                test.assertion,
                Assertion::StartBuffer | Assertion::EndBuffer
            )
    };
    let anchors = matches!(start.assertion, Assertion::Start | Assertion::StartBuffer)
        && matches!(end.assertion, Assertion::End | Assertion::EndBuffer);
    (capture_count == 0 && anchors && fixed(start) && fixed(end)).then_some(AnchoredRun {
        test: *test,
        min: *min,
    })
}

pub(super) fn class_run_of(
    instructions: &[Inst],
    sets: &[MatchSet],
    capture_count: usize,
) -> Option<Box<ClassRun>> {
    let [
        Inst::UnitRepeat {
            test,
            min: 1,
            max: UNBOUNDED,
            greedy: true,
            ..
        },
        Inst::Match,
    ] = instructions
    else {
        return None;
    };
    if capture_count != 0 {
        return None;
    }
    let passes = |unit: u32| match *test {
        UnitTest::Exact(expected) => unit == expected,
        UnitTest::Set(set) => sets[set as usize].contains(unit),
    };
    let mask = (0..ASCII_UNITS).fold(0u128, |mask, unit| mask | u128::from(passes(unit)) << unit);
    Some(Box::new(ClassRun {
        test: *test,
        table: ascii_table(mask),
        ranges: StartRanges::of(mask),
    }))
}

impl Program {
    /// The match of an `anchored_run` pattern over an ASCII subject: the whole subject where
    /// every unit passes and there are at least `min`, from the start only, else none.
    /// `None` where the pattern or subject is another kind.
    #[inline(always)]
    pub(super) fn anchored_run_found<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
    ) -> Option<Option<Found>> {
        let (run, Some(_)) = (self.anchored_run.as_ref()?, text.bytes()) else {
            return None;
        };
        let length = text.len();
        let whole = first == 0
            && length >= run.min as usize
            && self.run_end(run.test, text, 0, length) == length;
        Some(whole.then(|| Found {
            start: 0,
            end: length,
            captures: Vec::new(),
        }))
    }

    /// The match of a `class_run` pattern over an ASCII subject: `Some(None)` where no
    /// unit can start one, `Some(Some(found))` for the run of units from the first start, and
    /// `None` where the pattern or subject is another kind, or the start scan was wrong.
    #[inline(always)]
    pub(super) fn class_run_found<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
        sticky: bool,
    ) -> Option<Option<Found>> {
        let (test, Some(_)) = (self.class_run.as_deref()?.test, text.bytes()) else {
            return None;
        };
        let last = if sticky { first } else { text.len() };
        let Some(start) = self.next_start(text, first, last) else {
            return Some(None);
        };
        let end = self.run_end(test, text, start, text.len());
        (end > start).then(|| {
            Some(Found {
                start,
                end,
                captures: Vec::new(),
            })
        })
    }
}

impl ClassRun {
    /// The maximal runs of passing units of `bytes` from `first`, in order, in one pass.
    fn each_run(&self, bytes: &[u8], first: usize, mut found: impl FnMut(Range<usize>)) {
        if let Some(mask) = self
            .ranges
            .filter(|_| first == 0)
            .and_then(|ranges| ranges.class_mask(bytes))
        {
            return Self::runs_of_mask(mask, found);
        }
        let passes = |unit: &u8| self.table.contains(*unit);
        let mut at = first;
        while let Some(skipped) = bytes[at..].iter().position(passes) {
            let start = at + skipped;
            let end = bytes[start..]
                .iter()
                .position(|unit| !passes(unit))
                .map_or(bytes.len(), |taken| start + taken);
            found(start..end);
            at = end;
        }
    }

    /// The maximal runs of set bits of `mask`, in order, as ranges of units.
    fn runs_of_mask(mut mask: u64, mut found: impl FnMut(Range<usize>)) {
        while mask != 0 {
            let start = mask.trailing_zeros();
            let end = start + (mask >> start).trailing_ones();
            found(start as usize..end as usize);
            mask = mask.checked_shr(end).map_or(0, |rest| rest << end);
        }
    }
}
