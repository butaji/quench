//! How a region or body hands back its result, and the rows and helpers each ending uses.

use super::*;

/// How a region hands back its result: a loop region stores its word through the entry's result
/// pointer and returns status 0, or, where a call it made ended the run (`Exit::Status`), that call's
/// status; a function body returns its status and word in two registers, as a lane body does
/// (`lane_body_abi`), a leave with status `NATIVE_JS_STOPPED`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Region,
    Body,
}

impl Ending {
    /// The row of a backward jump: a loop region counts the edge in its entry record
    /// (`JumpPoll`); a function body has no such record, so it only polls (`JumpWatch`).
    /// The one place a poll row is chosen, so no body can reach the counting one.
    pub fn poll(self) -> Kind {
        match self {
            Self::Region => Kind::JumpPoll,
            Self::Body => Kind::JumpWatch,
        }
    }

    /// The row a conditional branch back runs first (`function::preludes`): the poll alone, which a loop region's
    /// also counts the edge with in its entry record (`PollCount`), as its `poll` jump does.
    pub fn watch(self) -> Kind {
        match self {
            Self::Region => Kind::PollCount,
            Self::Body => Kind::Poll,
        }
    }

    /// The helper a call row runs: a body's call is made on the activation its native frame runs
    /// (`LaneHelper::Call`), a loop region's on the lane's own (`LaneHelper::RegionCall`).
    pub fn call_helper(self) -> LaneHelper {
        match self {
            Self::Region => LaneHelper::RegionCall,
            Self::Body => LaneHelper::Call,
        }
    }

    /// The routine that leaves with a word its holes give, and the one that leaves with the
    /// word an exit stub pushed.
    pub(super) fn tails(self) -> (&'static str, &'static str) {
        match self {
            Self::Region => ("leave_word", "leave_pop"),
            Self::Body => ("leave_stop", "leave_stop_pop"),
        }
    }

    /// The holes of a leave routine that returns `word`.
    pub(super) fn holes(self, word: u64) -> [u64; HOLES] {
        padded_holes(match self {
            Self::Region => [word, 0, 0],
            Self::Body => [word, u64::from(crate::compiled::NATIVE_JS_STOPPED), 0],
        })
    }
}
