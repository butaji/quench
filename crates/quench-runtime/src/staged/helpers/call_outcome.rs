//! The call outcome: what a call's resolution or a callee's run decided, one type for every tier.
//!
//! The interpreter's `CallOutcome` (`requicken`, `finish_call!`) and the b-jit's callee status
//! (the status word a lane body or entry returns) decide the same things: dispatch a
//! sibling, switch a record's row, return a frame, leave the lane, continue with a value, resume,
//! complete with a value, end by an exception, find the callee unentered, or terminate. This file is
//! that one enum. A tier names its payloads through `CallProtocol`: the interpreter its row,
//! leave, value, resumption and frame pointer; the compiled tiers `Word`, whose status word is the
//! outcome's discriminant (`LaneStatus`, the one table of the status numbers).
//!
//! Core only: the stencil build mounts this file (`quench-bjit/stencils/staged.rs`), the host mounts
//! it through `quench-bjit/src/call_record.rs`, and the runtime through `staged/helpers/mod.rs`.

/// The payload types of a tier's call outcome.
pub trait CallProtocol {
    /// A row a sibling dispatch or a requicken names (the interpreter's `LaneRow`).
    type Row;
    /// The proof token a requicken carries for the facts its row assumes (the interpreter's `Assumes<N>`; `()` for a
    /// compiled tier, which erases it).
    type Assumed: Copy;
    /// A leave from the lane (the interpreter's `LaneExit`; a compiled tier's stop word).
    type Exit;
    /// A call's value (the interpreter's `Value`; a compiled tier's word).
    type Value;
    /// A resumption (the interpreter's `Resumed`).
    type Resumed;
    /// A frame's return point (the interpreter's `Ip`; a compiled tier's record PC).
    type Frame;
}

/// Where a requicken's record goes once its row is set.
#[derive(Clone, Copy)]
pub enum Then<Row> {
    /// Out of the lane at the record.
    Exit,
    /// To the sibling row.
    Sibling(Row),
}

/// What a call's resolution or a callee's run decided. `finish_call!` performs it in the interpreter.
pub enum CallOutcome<P: CallProtocol> {
    /// Dispatch the row as a sibling, carrying the view the handler names.
    Sibling(P::Row),
    /// Set the record to the row on its proof token, then continue as `Then` says.
    Requicken(P::Row, Then<P::Row>, P::Assumed),
    /// Return the frame's record: a frame call's record, or the record a native activation returned at.
    Frame(P::Frame),
    /// Leave the lane for this reason.
    Exit(P::Exit),
    /// The call's value: written to the result register and continued, or the completion of its caller.
    Next(P::Value),
    /// The resumption an activation or a native's completion made.
    Resume(P::Resumed),
    /// The activation whose record is `pc` completed with `value`.
    Returned { pc: u32, value: P::Value },
    /// The activation ended by an exception no handler covers, at record `pc`.
    Threw { pc: u32 },
    /// The callee returned `value` to a caller whose body was retired during the call, the call at record `pc`:
    /// the caller resumes at the record after it with the value as the call's result.
    Retired { pc: u32, value: P::Value },
    /// The callee was not entered: refused before any effect, or its cell held the stub. Nothing ran.
    NotEntered,
    /// The run terminated.
    Terminated,
}

/// The compiled tiers' protocol: no rows or resumptions; a leave is the stop word, a value a
/// word, and a frame a record PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word;

impl CallProtocol for Word {
    type Row = ();
    type Assumed = ();
    type Exit = u64;
    type Value = u64;
    type Resumed = ();
    type Frame = u32;
}

/// The general dispatch's return statuses count down from the top of `u32` by this many blocks
/// (`vm::compiled::MAX_JS_GENERAL_DISPATCH_BLOCKS`).
pub const GENERAL_DISPATCH_BLOCKS: u32 = 2048;
pub const GENERAL_RETURN_STATUS_BASE: u32 = u32::MAX - GENERAL_DISPATCH_BLOCKS;

/// The status of a native activation's completion at record `pc`: `GENERAL_RETURN_STATUS_BASE + pc`,
/// with the result word in the entry's result slot. The AOT trampoline (`vm::compiled::ahead_entry`)
/// emits this encoding as IR from `GENERAL_RETURN_STATUS_BASE` and `RETURN_PC_MASK`; this is its named
/// form, which the trampoline's test checks its status against.
pub const fn return_status(pc: u32) -> u32 {
    GENERAL_RETURN_STATUS_BASE + pc
}

/// The record a return status names, or `None` where `status` is not one (a named status, or no
/// status at all). The one decoder of `return_status`.
pub const fn return_status_pc(status: u32) -> Option<u32> {
    if status >= GENERAL_RETURN_STATUS_BASE {
        Some(status - GENERAL_RETURN_STATUS_BASE)
    } else {
        None
    }
}

/// The bits of a record's word its completion's PC is read from: the trampoline keeps their low 32
/// bits, which its IR narrows into the status word after the add of `GENERAL_RETURN_STATUS_BASE`.
pub const RETURN_PC_MASK: u32 = u32::MAX;

/// The discriminant table of the compiled status words: the one definition the stencils and the host
/// both read. Each named status is a word a body or entry returns; a return status (`return_status`)
/// is the one status that is not named, it names a record.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneStatus {
    /// The body of a stop with a result word naming where (`NATIVE_JS_STOPPED`); also the status
    /// of a callee's leave, whose word is `CALLEE_EXIT`-tagged.
    NativeJsStopped = 1,
    /// A terminated run (`TERMINATED_STATUS`), one past the runtime's raised status, which follows
    /// its Wasm trap codes (`vm::compiled::TRAPS`, asserted there).
    Terminated = 26,
    /// A lane body whose activation completes (`LANE_BODY_RETURNED`).
    Returned = GENERAL_RETURN_STATUS_BASE - 1,
    /// A callee entry cell that held the stub, so nothing ran (`LANE_BODY_NOT_ENTERED`).
    NotEntered = GENERAL_RETURN_STATUS_BASE - 2,
    /// A lane body whose activation ends by an exception no handler of its function covers
    /// (`LANE_BODY_THREW`).
    Threw = GENERAL_RETURN_STATUS_BASE - 3,
    /// A callee returned to a caller whose body was retired during the call (`LANE_BODY_RETIRED`): the
    /// word is the callee's return value, and the lane resumes the caller at the call's return PC.
    Retired = GENERAL_RETURN_STATUS_BASE - 4,
}

impl LaneStatus {
    /// Every named status.
    pub const ALL: [LaneStatus; 6] = [
        Self::NativeJsStopped,
        Self::Terminated,
        Self::Returned,
        Self::NotEntered,
        Self::Threw,
        Self::Retired,
    ];

    /// The named status `status` is, or `None` where it is a return status naming a PC
    /// (`>= GENERAL_RETURN_STATUS_BASE`) or no status at all.
    pub fn of(status: u32) -> Option<Self> {
        match status {
            NATIVE_JS_STOPPED => Some(Self::NativeJsStopped),
            TERMINATED_STATUS => Some(Self::Terminated),
            LANE_BODY_RETURNED => Some(Self::Returned),
            LANE_BODY_NOT_ENTERED => Some(Self::NotEntered),
            LANE_BODY_THREW => Some(Self::Threw),
            LANE_BODY_RETIRED => Some(Self::Retired),
            _ => None,
        }
    }
}

pub const NATIVE_JS_STOPPED: u32 = LaneStatus::NativeJsStopped as u32;
pub const TERMINATED_STATUS: u32 = LaneStatus::Terminated as u32;
pub const LANE_BODY_RETURNED: u32 = LaneStatus::Returned as u32;
pub const LANE_BODY_NOT_ENTERED: u32 = LaneStatus::NotEntered as u32;
pub const LANE_BODY_THREW: u32 = LaneStatus::Threw as u32;
pub const LANE_BODY_RETIRED: u32 = LaneStatus::Retired as u32;

impl CallOutcome<Word> {
    /// Decodes a native run's raw `(status, word)` boundary into its outcome; `returned_pc` is read only
    /// for `Returned`, `Threw` and `Retired`.
    #[inline]
    pub fn decode(status: u32, word: u64, returned_pc: impl FnOnce() -> u32) -> Self {
        match LaneStatus::of(status) {
            Some(LaneStatus::Terminated) => Self::Terminated,
            Some(LaneStatus::Returned) => Self::Returned {
                pc: returned_pc(),
                value: word,
            },
            Some(LaneStatus::Threw) => Self::Threw { pc: returned_pc() },
            Some(LaneStatus::NativeJsStopped) => Self::Exit(word),
            Some(LaneStatus::NotEntered) => Self::NotEntered,
            Some(LaneStatus::Retired) => Self::Retired {
                pc: returned_pc(),
                value: word,
            },
            None => Self::Frame(return_status_pc(status).unwrap_or(0)),
        }
    }

    /// The `(status, word)` a body or entry returns this outcome with: the inverse of `decode`. A
    /// completion's PC is not in its status: the lane reads it from the record, as `decode` is told.
    pub fn encode(self) -> (u32, u64) {
        match self {
            Self::Exit(word) => (NATIVE_JS_STOPPED, word),
            Self::Frame(pc) => (return_status(pc), 0),
            Self::Returned { value, .. } => (LANE_BODY_RETURNED, value),
            Self::Threw { .. } => (LANE_BODY_THREW, 0),
            Self::Retired { value, .. } => (LANE_BODY_RETIRED, value),
            Self::NotEntered => (LANE_BODY_NOT_ENTERED, 0),
            Self::Terminated => (TERMINATED_STATUS, 0),
            Self::Sibling(_) | Self::Requicken(..) | Self::Next(_) | Self::Resume(_) => {
                unreachable!("a call's value, sibling, requicken or resumption is no body status")
            }
        }
    }
}
