//! Stackful coroutines (`Cell::Coroutine`): state machine, active call stack, and root tracing.

use super::*;
use crate::vm::activation::FrameRecord;

mod calls;
mod frames;
mod ops;

/// Lifecycle state of a stackful coroutine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoroutineStatus {
    /// Created or yielded; ready to be resumed.
    Suspended,
    /// Currently executing (top of active coroutine stack).
    Running,
    /// Suspended at a nested coroutine resumption (waiting on child coroutine).
    Normal,
    /// Returned normally or terminated with an uncaught error.
    Dead,
}

/// Result of resuming a coroutine from the embedding/host API.
#[derive(Clone, Debug)]
pub enum CoroutineResume {
    /// Suspended via `yield_coroutine`, carrying yielded values as rooted handles.
    Yielded(Vec<crate::RootId>),
    /// Completed cleanly, carrying final return values as rooted handles.
    Returned(Vec<crate::RootId>),
}

/// Internal VM outcome of resuming a coroutine.
pub(crate) enum CoroutineStep {
    Yielded(Vec<Value>),
    Returned(Vec<Value>),
}

/// Pending caller frame metadata saved relative to a coroutine's base frame index.
#[derive(Clone, Copy, Debug)]
pub struct SavedCoroutineCall {
    pub caller_offset: usize,
    pub call_pc: u32,
    pub destination: Register,
    pub returns: bool,
    pub caller_program: Option<ProgramId>,
}

/// Heap-owned state of a stackful coroutine cell (`Cell::Coroutine`).
#[derive(Clone, Debug)]
pub struct CoroutineState {
    pub status: CoroutineStatus,
    pub entry_callee: Value,
    pub saved_frames: Vec<Box<FrameRecord>>,
    pub saved_pending: Vec<SavedCoroutineCall>,
    pub yield_destination: Option<Register>,
    pub yield_returns: bool,
    pub started: bool,
}

impl CoroutineState {
    pub(crate) fn new_suspended(entry_callee: Value) -> Self {
        Self {
            status: CoroutineStatus::Suspended,
            entry_callee,
            saved_frames: Vec::new(),
            saved_pending: Vec::new(),
            yield_destination: None,
            yield_returns: false,
            started: false,
        }
    }

    pub(crate) fn new_root() -> Self {
        Self {
            status: CoroutineStatus::Running,
            entry_callee: Value::UNDEFINED,
            saved_frames: Vec::new(),
            saved_pending: Vec::new(),
            yield_destination: None,
            yield_returns: false,
            started: true,
        }
    }

    /// Traces all GC references held by the suspended coroutine (delegating frame tracing to `FrameRecord`).
    pub(crate) fn extend_roots(&self, out: &mut Vec<Value>) {
        out.push(self.entry_callee);
        for frame in &self.saved_frames {
            frame.extend_roots(out);
        }
    }

    /// Reports all programs whose code this suspended coroutine can still resume.
    pub(crate) fn program_references(&self, mut visit: impl FnMut(ProgramId)) {
        for frame in &self.saved_frames {
            visit(frame.program);
        }
        for pending in &self.saved_pending {
            if let Some(program) = pending.caller_program {
                visit(program);
            }
        }
    }

    pub(crate) fn payload_bytes(&self) -> usize {
        let frames_bytes = self.saved_frames.len() * std::mem::size_of::<FrameRecord>()
            + self
                .saved_frames
                .iter()
                .map(|f| (f.registers.len() + f.locals.len()) * std::mem::size_of::<Value>())
                .sum::<usize>();
        let pending_bytes = self.saved_pending.capacity() * std::mem::size_of::<SavedCoroutineCall>();
        frames_bytes + pending_bytes
    }

    pub(in crate::vm) fn clear_saved(&mut self) {
        self.saved_frames.clear();
        self.saved_pending.clear();
        self.yield_destination = None;
        self.yield_returns = false;
    }
}

/// Currently running coroutine entry on `Vm::coroutines.active`.
pub(in crate::vm) struct ActiveCoroutine {
    pub cell: Value,
    pub base_frame: usize,
    pub host_call_depth: u32,
}

/// Transient capture populated across unwind when a coroutine yields.
pub(in crate::vm) struct CoroutineYieldCapture {
    pub values: Vec<Value>,
    pub saved_pending: Vec<SavedCoroutineCall>,
    pub yield_destination: Option<Register>,
    pub yield_returns: bool,
}

/// Per-VM coroutine execution state (`Vm::coroutines`).
pub(in crate::vm) struct CoroutineRuntime {
    pub active: Vec<ActiveCoroutine>,
    pub root_cell: Option<Value>,
    pub host_call_depth: u32,
    pub pending_yield: Option<CoroutineYieldCapture>,
}

impl CoroutineRuntime {
    pub(in crate::vm) fn new() -> Self {
        Self {
            active: Vec::new(),
            root_cell: None,
            host_call_depth: 0,
            pending_yield: None,
        }
    }

    pub(in crate::vm) fn clear(&mut self) {
        self.active.clear();
        self.root_cell = None;
        self.host_call_depth = 0;
        self.pending_yield = None;
    }
}
