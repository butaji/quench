//! Lifecycle, reference and end-of-stream state shared by host handles.
//!
//! Each type holds one fact and only exposes the transitions the runtime
//! allows, so a handle cannot hold a combination such as "closed but not
//! closing".

use crate::host::SharedNodeState;
use crate::modules::js::{node_state, Context, InNodeHost};
use quench_runtime::RootId;

/// Whether a handle still accepts work or is closing. A closed handle is removed from its
/// table, so the closed state has no value of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Liveness {
    #[default]
    Open,
    Closing,
}

impl Liveness {
    /// Moves an open handle into closing. Returns false when it was already closing.
    pub(crate) fn begin_closing(&mut self) -> bool {
        match self {
            Self::Open => {
                *self = Self::Closing;
                true
            }
            Self::Closing => false,
        }
    }

    pub(crate) fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }

    pub(crate) fn is_closing(self) -> bool {
        matches!(self, Self::Closing)
    }
}

/// A one-bit latch for work that is queued or under way: the first `arm` wins and the
/// latch stays armed until `clear`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Latch {
    #[default]
    Clear,
    Armed,
}

impl Latch {
    /// Arms the latch. Returns false when it was already armed.
    pub(crate) fn arm(&mut self) -> bool {
        match self {
            Self::Clear => {
                *self = Self::Armed;
                true
            }
            Self::Armed => false,
        }
    }

    pub(crate) fn is_armed(self) -> bool {
        matches!(self, Self::Armed)
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::Clear;
    }
}

/// Whether a handle keeps the event loop alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum RefState {
    #[default]
    Referenced,
    Unreferenced,
}

impl RefState {
    pub(crate) fn has_ref(self) -> bool {
        matches!(self, Self::Referenced)
    }
}

impl From<bool> for RefState {
    fn from(referenced: bool) -> Self {
        if referenced {
            Self::Referenced
        } else {
            Self::Unreferenced
        }
    }
}

/// Sets the reference state `lookup` finds; false, changing nothing, when no handle matches.
pub(crate) fn set_ref(
    c: &mut impl InNodeHost,
    value: bool,
    lookup: impl FnOnce(&mut SharedNodeState) -> Option<&mut RefState>,
) -> bool {
    let shared = node_state(c);
    let mut state = shared.borrow_mut();
    lookup(&mut *state)
        .map(|referenced| *referenced = RefState::from(value))
        .is_some()
}

/// The reference state `lookup` finds in the shared node state, or None when no handle matches.
pub(crate) fn has_ref(
    c: &mut impl InNodeHost,
    lookup: impl FnOnce(&SharedNodeState) -> Option<&RefState>,
) -> Option<bool> {
    let shared = node_state(c);
    let state = shared.borrow();
    lookup(&*state).map(|referenced| referenced.has_ref())
}

/// Which directions of a stream have reached end-of-stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Ends {
    #[default]
    Open,
    ReadEnded,
    WriteEnded,
    Both,
}

impl Ends {
    pub(crate) fn read_ended(self) -> bool {
        matches!(self, Self::ReadEnded | Self::Both)
    }

    pub(crate) fn write_ended(self) -> bool {
        matches!(self, Self::WriteEnded | Self::Both)
    }

    pub(crate) fn end_read(&mut self) {
        *self = match *self {
            Self::Open | Self::ReadEnded => Self::ReadEnded,
            Self::WriteEnded | Self::Both => Self::Both,
        };
    }

    pub(crate) fn end_write(&mut self) {
        *self = match *self {
            Self::Open | Self::WriteEnded => Self::WriteEnded,
            Self::ReadEnded | Self::Both => Self::Both,
        };
    }
}

/// The negated errno of a failed operation, `fallback` when the error carries none.
pub(crate) fn errno_status(error: &std::io::Error, fallback: i32) -> i32 {
    -error.raw_os_error().unwrap_or(fallback)
}

/// A completed operation as a JS status: zero on success, else its negated errno.
pub(crate) fn status(c: &mut Context<'_>, result: std::io::Result<()>, fallback: i32) -> RootId {
    c.number(result.err().map_or(0, |e| errno_status(&e, fallback)) as f64)
}
