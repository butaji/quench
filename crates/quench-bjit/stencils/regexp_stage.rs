//! The b-jit's projection of the regexp `Machine` (`Stencil`) and the search driver's routines
//! around the rows (`backtrack`, `restart`, `enter`), which the stitcher places as rows of their
//! own. The stage is to the regexp rows what `facade.rs` is to the JavaScript rows: how a value,
//! a register or a frame is a machine word here. The rows (`regexp_rows.rs`) run `quench_regexp`'s
//! own instruction rows (`backtrack::machine`, mounted here from its files) on it. The routines
//! are the driver of every projection: the interpreter's `Program::run` and the u-jit's
//! `emit_search` pop frames and restart the same way.
//!
//! The stage keeps the u-jit's search state: the subject's bytes and length in the third and
//! fourth pins, the position in the first and the backtracking stack's top in the second, the
//! registers as the frame, and the entry's words (`CONTEXT_*`) behind the context. A frame is
//! the u-jit's (`FRAME_WORDS`: an id, two operands); a resume id indexes the program's table of
//! rows (`RegexpProgram::resumes`), where the u-jit's code dispatches on it.
#![allow(dead_code)]

use crate::regexp_layout::*;
use crate::words::{S, hole64};

#[path = "../../quench-regexp/src/backtrack/insts.rs"]
pub(crate) mod insts;
#[path = "../../quench-regexp/src/backtrack/machine.rs"]
pub(crate) mod machine;
#[path = "../../quench-regexp/src/backtrack/matcher.rs"]
pub(crate) mod matcher;
pub(crate) use insts::{Assertion, Inst, UnitTest};
/// The units of an ASCII subject (the matcher's `super::ASCII_UNITS`).
pub(crate) const ASCII_UNITS: u32 = 128;
use machine::{self as m, Cursor, Machine, Resumed, Step};
use matcher::{Admission, AssertionTest, LookStage, MatchStage, NativeLook, admits};

/// A row's way on: the next pc's row, the taken pc's row, the backtrack row, or a row by its
/// address (a pc or resume the stitcher does not patch in, or a leave routine).
pub(crate) enum Way {
    Next(S),
    Taken(S),
    Fail(S),
    Jump(S, usize),
}

const WORD: usize = core::mem::size_of::<usize>();
const FRAME_BYTES: usize = FRAME_WORDS * WORD;
pub use machine::{CLASS_COUNT_SHIFT, CLASS_NONE, CLASS_OVERFLOW};
/// The bit an ASCII letter and its other case differ by (`native::CASE_BIT`).
pub const CASE_BIT: usize = 0x20;
/// `Machine`'s unbounded count (`machine::UNBOUNDED`).
const UNBOUNDED: u32 = machine::UNBOUNDED;
/// The stage's subject pointer and length slots in `p`.
const SUBJECT_SLOT: usize = 2;
const LENGTH_SLOT: usize = 3;
/// A frame's second word.
const FRAME_SECOND_WORD: usize = 2;
/// A bit set's word width in bits, and the mask of a unit's bit index within its word.
const BITS_PER_MASK_WORD: usize = 64;
const MASK_BIT_INDEX_MASK: usize = 63;
/// The assertion codes past the first two (`assertion`'s order).
const ASSERTION_START_BUFFER: u8 = 2;
const ASSERTION_END_BUFFER: u8 = 3;
const ASSERTION_END_BUFFER_OPTIONAL_NEWLINE: u8 = 4;
const ASSERTION_BOUNDARY: u8 = 5;

/// The class-ends leaf's signature (`native_class_ends`).
type ClassEnds = unsafe extern "C" fn(
    usize,
    usize,
    *const u8,
    usize,
    usize,
    *mut usize,
    *mut usize,
    usize,
) -> usize;

/// The regexp `Machine` of a row: the search state, the program record, and what a row sets
/// before running its instruction (a lookahead's mark slot, negativity and end).
pub(crate) struct Stencil {
    pub(crate) s: S,
    pub(crate) program: &'static RegexpProgram,
    /// A push found the stack full: the row leaves through the overflow routine.
    pub(crate) overflowed: bool,
    pub(crate) look: (usize, bool, u32),
}

crate::projection!(Stencil => StencilStage);

/// The test of a test word.
#[inline(always)]
pub(crate) fn test_of(word: u64) -> UnitTest {
    if word & TEST_SET != 0 {
        UnitTest::Set(word as u32)
    } else {
        UnitTest::Exact(word as u32)
    }
}

/// The test of the hole `H`, of the kind `T` (`EXACT`, `SET`).
#[inline(always)]
pub(crate) fn test<const T: u8, const H: u8>() -> UnitTest {
    let value = hole64::<H>() as u32;
    if T == SET {
        UnitTest::Set(value)
    } else {
        UnitTest::Exact(value)
    }
}

#[inline(always)]
pub(crate) const fn assertion(code: u8) -> Assertion {
    match code {
        0 => Assertion::Start,
        1 => Assertion::End,
        ASSERTION_START_BUFFER => Assertion::StartBuffer,
        ASSERTION_END_BUFFER => Assertion::EndBuffer,
        ASSERTION_END_BUFFER_OPTIONAL_NEWLINE => Assertion::EndBufferOptionalNewline,
        ASSERTION_BOUNDARY => Assertion::Boundary,
        _ => Assertion::NonBoundary,
    }
}

impl Stencil {
    #[inline(always)]
    pub(crate) unsafe fn of(s: S) -> Self {
        // SAFETY: hole 0 is the stitched program's record, which lives as long as its code.
        let program = unsafe { &*(hole64::<HOLE_PROGRAM>() as *const RegexpProgram) };
        Self {
            s,
            program,
            overflowed: false,
            look: (0, false, 0),
        }
    }

    #[inline(always)]
    pub(crate) fn context(&self, offset: usize) -> usize {
        // SAFETY: the entry keeps its words behind the context.
        unsafe { *((self.s.ctx + offset) as *const usize) }
    }

    #[inline(always)]
    pub(crate) fn set_context(&mut self, offset: usize, value: usize) {
        // SAFETY: as `context`.
        unsafe { *((self.s.ctx + offset) as *mut usize) = value }
    }

    /// The id of the resume of `kind` at `pc`.
    #[inline(always)]
    pub(crate) fn resume_id(&self, kind: u8, pc: u32) -> usize {
        FIRST_RESUME + kind as usize * self.program.insts + pc as usize
    }

    /// Pushes a frame `(id, first, second)`; a full stack marks the row overflowed.
    #[inline(always)]
    pub(crate) fn push_frame(&mut self, id: usize, first: usize, second: usize) {
        let top = self.s.p[1];
        let after = top + FRAME_BYTES;
        if after > self.context(CONTEXT_STACK_END) {
            self.overflowed = true;
            return;
        }
        // SAFETY: `top..after` lies below the stack's end.
        unsafe {
            let frame = top as *mut usize;
            *frame = id;
            *frame.add(1) = first;
            *frame.add(FRAME_SECOND_WORD) = second;
        }
        self.s.p[1] = after;
    }

    /// The frame at `address`: its id and operands.
    #[inline(always)]
    pub(crate) fn frame(address: usize) -> [usize; FRAME_WORDS] {
        // SAFETY: `address` is a pushed frame.
        unsafe { *(address as *const [usize; FRAME_WORDS]) }
    }

    /// The register a restore frame names gets its old value back (`Machine::restore`).
    #[inline(always)]
    pub(crate) fn write_back(&mut self, [_, register, value]: [usize; FRAME_WORDS]) {
        self.restore(register as u32, value);
    }

    /// Where `step` goes: the next or taken pc's row (patched), any other pc's row by its
    /// address, the backtrack row, or a leave routine.
    #[inline(always)]
    pub(crate) fn finish(mut self, step: Step<usize>, next: u32, taken: u32) -> Way {
        if self.overflowed {
            return Way::Jump(self.s, self.program.overflow);
        }
        match step {
            Step::Continue(cursor) => {
                self.s.p[0] = cursor.position;
                if cursor.pc == next {
                    Way::Next(self.s)
                } else if cursor.pc == taken {
                    Way::Taken(self.s)
                } else {
                    // SAFETY: every pc has a row.
                    Way::Jump(self.s, unsafe { *self.program.pcs.add(cursor.pc as usize) })
                }
            }
            Step::Fail | Step::Branched => Way::Fail(self.s),
            Step::Accept => Way::Jump(self.s, self.program.accept),
        }
    }

    #[inline(always)]
    pub(crate) fn mask_has([low, high]: [u64; 2], unit: usize) -> bool {
        (if unit & BITS_PER_MASK_WORD == 0 {
            low
        } else {
            high
        }) >> (unit & MASK_BIT_INDEX_MASK)
            & 1
            != 0 // a select: an indexed pair spills
    }
}

/// The stencil's lookaround stack: a mark is the frame's address, and the body's outcome keeps or
/// undoes the frames above it (`matcher::body_matched`).
impl LookStage for Stencil {
    type Mark = usize;

    #[inline(always)]
    fn mark(&mut self) -> usize {
        self.s.p[1]
    }

    /// Pops and undoes every frame above `mark`, the mark's own frame then dropped.
    #[inline(always)]
    fn undo_to(&mut self, mark: usize) {
        while self.s.p[1] != mark + FRAME_BYTES {
            self.s.p[1] -= FRAME_BYTES;
            let frame = Self::frame(self.s.p[1]);
            if frame[0] == RESTORE {
                self.write_back(frame);
            }
        }
        self.s.p[1] = mark;
    }

    /// Moves the restore frames above `mark` down over it, in order, and drops the rest.
    #[inline(always)]
    fn keep_restores(&mut self, mark: usize) {
        let (mut from, mut to) = (mark + FRAME_BYTES, mark);
        while from != self.s.p[1] {
            let frame = Self::frame(from);
            if frame[0] == RESTORE {
                // SAFETY: `to` is below `from`, a frame of the stack.
                unsafe { *(to as *mut [usize; FRAME_WORDS]) = frame };
                to += FRAME_BYTES;
            }
            from += FRAME_BYTES;
        }
        self.s.p[1] = to;
    }
}

/// The lookaround frames of the stencil: a mark is kept in its context slot, and the frame at the
/// mark holds the position its lookaround began at.
impl NativeLook for Stencil {
    #[inline(always)]
    fn set_look_mark(&mut self, key: u32, mark: usize) {
        self.set_context(CONTEXT_MARKS + key as usize, mark);
    }

    #[inline(always)]
    fn look_mark(&mut self, key: u32) -> usize {
        self.context(CONTEXT_MARKS + key as usize)
    }

    #[inline(always)]
    fn push_look_fail(&mut self, pc: u32, position: usize) {
        let id = self.resume_id(RESUME_LOOK_FAIL, pc);
        self.push_frame(id, position, 0);
    }

    #[inline(always)]
    fn look_position(&mut self, mark: usize) -> usize {
        Self::frame(mark)[1]
    }
}

impl MatchStage for Stencil {
    type Pos = usize;
    type Unit = usize;
    type Flag = bool;
    type Test = UnitTest;
    matcher::scalar_match_ops!();

    #[inline(always)]
    fn length(&mut self) -> usize {
        self.s.p[LENGTH_SLOT]
    }

    #[inline(always)]
    fn unit_at(&mut self, index: usize) -> usize {
        // SAFETY: the subject holds `index`, which lies before its length.
        unsafe { usize::from(*(self.s.p[SUBJECT_SLOT] as *const u8).add(index)) }
    }

    /// An ASCII subject's unit: a literal at or past 128 matches none, a set by its ASCII table.
    #[inline(always)]
    fn passes(&mut self, unit: usize, test: UnitTest) -> bool {
        match test {
            UnitTest::Exact(expected) => unit == expected as usize,
            // SAFETY: a set test names one of the program's sets, whose table has every byte unit.
            UnitTest::Set(set) => unsafe { (*self.program.sets.add(set as usize))[unit] != 0 },
        }
    }

    #[inline(always)]
    fn unit_equal(&mut self, left: usize, right: usize) -> bool {
        left == right
    }

    /// A unit the folding table marks loses its case bit: the form both case partners share.
    #[inline(always)]
    fn fold_unit(&mut self, unit: usize, unicode: bool) -> usize {
        if Self::mask_has(self.program.folds[usize::from(unicode)], unit) {
            unit & !CASE_BIT
        } else {
            unit
        }
    }

    #[inline(always)]
    fn in_ranges(&mut self, unit: usize, ranges: &[(u32, u32)]) -> bool {
        let unit = unit as u32;
        let mut index = 0;
        while index < ranges.len() {
            let (first, last) = ranges[index];
            if first <= unit && unit <= last {
                return true;
            }
            index += 1;
        }
        false
    }
}

/// Pops frames: a restore writes its register back and the pops go on, a barrier goes on to
/// the restart row (taken), a resume to its row.
#[inline(always)]
pub(crate) unsafe fn backtrack(s: S) -> Way {
    let mut stage = unsafe { Stencil::of(s) };
    loop {
        stage.s.p[1] -= FRAME_BYTES;
        let frame = Stencil::frame(stage.s.p[1]);
        match frame[0] {
            RESTORE => stage.write_back(frame),
            BARRIER => return Way::Taken(stage.s),
            // SAFETY: a resume id indexes the program's resumes.
            id => {
                return Way::Jump(stage.s, unsafe {
                    *stage.program.resumes.add(id - FIRST_RESUME)
                });
            }
        }
    }
}

/// The start past the units a leading repeat takes (`restart_skip`): the first start it does not.
#[inline(always)]
fn skip_leading_repeat(stage: &mut Stencil, mut start: usize) -> usize {
    let skipped = test_of(stage.program.restart_skip);
    while matcher::takes_unit(stage, skipped, start) {
        start += 1;
    }
    start
}

/// The first start after `start`, up to `last`, that the mode admits; none past `last`.
#[inline(always)]
fn next_admitted_start<const MODE: u8>(
    stage: &mut Stencil,
    mut start: usize,
    last: usize,
) -> Option<usize> {
    let [at_start, at_end, units] = stage.program.restart;
    let admission = Admission {
        at_start: at_start != 0,
        at_end: at_end != 0,
        units: test_of(units),
    };
    loop {
        start += 1;
        if start > last {
            return None;
        }
        if MODE == RESTART_EVERY || admits(stage, admission, start) {
            return Some(start);
        }
    }
}

/// The run from this start failed: the caller finds the next start (`RESTART_CALLER`), or the
/// row moves to the next position past it (past the units its leading repeat took, where
/// `SKIPS`) that the mode admits and runs from there above a new barrier (taken: the entry's
/// row), failing past the last start.
#[inline(always)]
pub(crate) unsafe fn restart<const MODE: u8, const SKIPS: u8>(s: S) -> Way {
    let mut stage = unsafe { Stencil::of(s) };
    if MODE == RESTART_CALLER {
        return Way::Jump(stage.s, stage.program.fail);
    }
    let mut start = stage.context(CONTEXT_START);
    if SKIPS != 0 {
        start = skip_leading_repeat(&mut stage, start);
    }
    let last = stage.context(CONTEXT_LAST);
    let Some(start) = next_admitted_start::<MODE>(&mut stage, start, last) else {
        return Way::Jump(stage.s, stage.program.fail);
    };
    stage.set_context(CONTEXT_START, start);
    // SAFETY: the entry's found word is the caller's start out-parameter.
    unsafe { *(stage.context(CONTEXT_FOUND) as *mut usize) = start };
    stage.s.p[0] = start;
    stage.push_frame(BARRIER, 0, 0);
    if stage.overflowed {
        return Way::Jump(stage.s, stage.program.overflow);
    }
    Way::Taken(stage.s)
}

/// The first row: the run's barrier, then the entry instruction's row (taken).
#[inline(always)]
pub(crate) unsafe fn enter(s: S) -> Way {
    let mut stage = unsafe { Stencil::of(s) };
    stage.push_frame(BARRIER, 0, 0);
    if stage.overflowed {
        return Way::Jump(stage.s, stage.program.overflow);
    }
    Way::Taken(stage.s)
}

#[path = "regexp_stage/machine_stage.rs"]
mod machine_stage;
#[path = "regexp_stage/resumes.rs"]
mod resumes;
