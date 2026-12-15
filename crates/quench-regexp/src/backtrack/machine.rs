//! The VM's instructions, each meaning written once over a `Machine`: the interpreter runs
//! them on its own state (`specialize::Concrete`), and a native compiler implements the same
//! operations as code generation, so its code for an instruction is the function below
//! specialized to the instruction's static operands (the first Futamura projection), not a
//! second copy of the meaning.
//!
//! Control flow is part of the machine: `require` fails the run where a flag does not hold,
//! `when` makes an effect conditional, `choose` continues one of two ways. The interpreter
//! reads the flag; an emitting machine branches on it and goes on along both paths.
use super::matcher::{
    admits, assertion_holds, last_passing, run_start, same_units, taken_end, takes_unit,
    Admission, AssertionTest, MatchStage,
};

// The instructions a lookbehind body runs, read backward, and backreferences either way.
#[path = "machine/backward.rs"]
mod backward;
// Each instruction's row.
#[path = "machine/step.rs"]
mod step;
// The dynamic accesses and control flow the instructions are written over.
#[path = "machine/captures.rs"]
mod captures;
#[path = "machine/interface.rs"]
mod interface;
#[path = "machine/loops.rs"]
mod loops;
#[path = "machine/matching.rs"]
mod matching;
#[path = "machine/resume.rs"]
mod resume;
#[path = "machine/restart.rs"]
mod restart;
pub use backward::{
    backreference, capture_close_back, class_widths, give_back_back, take_more_back, unit_back,
    unit_repeat_back,
};
pub use captures::{capture_close, capture_open, reset_captures};
pub use interface::Machine;
pub use loops::{empty_check, loop_head, loop_init, loop_iterate, loop_tail};
pub use matching::{assertion, dispatch, guarded_split, look, look_succeed, split, unit, unit_repeat};
pub use resume::{give_back, resume, take_more, Resumed};
pub use restart::{leading_asserts, next_restart, Restarts};
pub use step::step;

/// `Machine::class_ends`' result (`native::native_class_ends`) where no match of the class is at the position.
pub const CLASS_NONE: usize = usize::MAX;
/// `Machine::class_ends`' result (`native::native_class_ends`) where the stack has no room for the shorter matches.
pub const CLASS_OVERFLOW: usize = usize::MAX - 1;
/// A packed result's count of shorter matches is above this many bits.
pub const CLASS_COUNT_SHIFT: u32 = u32::BITS;
/// A static count that exceeds any subject (`Inst::UnitRepeat`, `Inst::LoopHead`).
pub const UNBOUNDED: u32 = u32::MAX;
/// A loop whose body cannot match empty keeps no iteration start (`Inst::LoopTail`).
pub const NO_START: u32 = u32::MAX;
/// A capture's registers: its start, then its end.
pub const CAPTURE_REGISTERS: u32 = 2;

/// A machine position: the next instruction, static, and the subject position it reads at.
#[derive(Clone, Copy)]
pub struct Cursor<P = usize> {
    pub pc: u32,
    pub position: P,
}

impl<P: Copy> Cursor<P> {
    /// The cursor a run starts or resumes at.
    #[inline]
    pub fn at(pc: u32, position: P) -> Self {
        Self { pc, position }
    }

    #[inline(always)]
    pub fn next(self) -> Self {
        Self {
            pc: self.pc + 1,
            ..self
        }
    }

    #[inline]
    pub fn jump(self, pc: u32) -> Self {
        Self { pc, ..self }
    }

    /// The next instruction, `position` taken as the new subject position.
    #[inline(always)]
    pub fn then_at(self, position: P) -> Self {
        Self {
            pc: self.pc + 1,
            position,
        }
    }
}

/// What one instruction does to the machine.
#[derive(Clone, Copy)]
pub enum Step<P = usize> {
    /// Continue at the cursor.
    Continue(Cursor<P>),
    /// The instruction fails: backtrack.
    Fail,
    /// The run ends in a match at the current position.
    Accept,
    /// An emitting machine branched (`Machine::choose`) and finished both paths itself.
    Branched,
}

type At<M> = Cursor<<M as MatchStage>::Pos>;
type Next<M> = Step<<M as MatchStage>::Pos>;

#[inline]
pub fn start_register(capture: u32) -> u32 {
    capture * CAPTURE_REGISTERS
}

/// Writes `register`, keeping its old value on the stack for backtracking.
#[inline(always)]
pub fn set<M: Machine>(machine: &mut M, register: u32, value: M::Pos) {
    let old = machine.load(register);
    machine.push_restore(register, old);
    machine.store(register, value);
}

/// Writes both bounds of `capture`, keeping the old pair on the stack.
#[inline(always)]
pub fn set_capture<M: Machine>(machine: &mut M, capture: u32, (start, end): (M::Pos, M::Pos)) {
    let bound = start_register(capture);
    let (old_start, old_end) = (machine.load(bound), machine.load(bound + 1));
    machine.push_capture_restore(capture, old_start, old_end);
    machine.store(bound, start);
    machine.store(bound + 1, end);
}
