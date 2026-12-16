//! The records of live handles the shared host keeps: sockets, servers and child processes,
//! and the state a module makes on first use.

pub(crate) struct NetSocket {
    pub(crate) root: quench_runtime::RootId,
    pub(crate) encoding: Option<String>,
    pub(crate) parent_server: Option<u64>,
    pub(crate) write_callbacks: std::collections::VecDeque<quench_runtime::RootId>,
}

/// A child's exit: its code, else the signal that ended it.
pub(crate) type ExitFact = (Option<i32>, Option<String>);

/// A child handle's lifecycle: open until the loop takes its exit, then closing for that poll and
/// closed after it, the exit kept for its `close` event. // AUDIT(TOD-2543 #31) open work order (do it, then delete this comment; never delete it unfixed): fold the terminal-stream facts into this one lifecycle enum and delete the separate flags.
pub(crate) enum ChildHandlePhase {
    Open,
    Closing(ExitFact),
    Closed(ExitFact),
}

impl ChildHandlePhase {
    /// The exit the child has, once the loop took it.
    pub(crate) fn exit(&self) -> Option<&ExitFact> {
        match self {
            Self::Open => None,
            Self::Closing(exit) | Self::Closed(exit) => Some(exit),
        }
    }
}

/// Whether a child's `close` event was dispatched.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CloseEvent {
    #[default]
    Pending,
    Dispatched,
}

pub(crate) struct SharedChildProcess {
    pub(crate) cancel: crate::modules::child_process_shared_vm::Cancellation, // AUDIT(TOD-2543 #31) open work order (do it, then delete this comment; never delete it unfixed): store only the ChildHandlePhase lifecycle here; close_dispatched becomes a variant.
    pub(crate) handle_phase: ChildHandlePhase,
    pub(crate) referenced: crate::modules::handle_state::RefState,
    pub(crate) close: CloseEvent,
    pub(crate) child: Option<quench_runtime::RootId>,
    pub(crate) stdout: Option<quench_runtime::RootId>,
    pub(crate) stderr: Option<quench_runtime::RootId>,
    #[cfg(unix)]
    pub(crate) stdout_pipe: crate::modules::child_process_output_shared_vm::Output,
    #[cfg(unix)]
    pub(crate) stderr_pipe: crate::modules::child_process_output_shared_vm::Output,
    pub(crate) stdin_stream: Option<quench_runtime::RootId>,
    pub(crate) stdin: crate::modules::child_process_input_shared_vm::Input,
    #[cfg(unix)]
    pub(crate) extra_inputs: Vec<(usize, crate::modules::child_process_input_shared_vm::Input)>,
    #[cfg(unix)]
    pub(crate) extra_outputs: Vec<(
        usize,
        crate::modules::child_process_output_shared_vm::Output,
    )>,
    pub(crate) ipc: Option<crate::modules::child_process_ipc_shared_vm::IpcChannel>,
    pub(crate) ipc_pipe: Option<u64>,
    pub(crate) events: std::sync::mpsc::Receiver<ChildProcessEvent>,
    /// Held until the loop delivers the child's exit; dropping it lets the waiter reap the
    /// child, which stays signalable as a zombie until then, as under Node.
    pub(crate) reap: Option<std::sync::mpsc::Sender<()>>,
    pub(crate) stdout_terminal: bool,
    pub(crate) stderr_terminal: bool,
}

pub(crate) enum ChildProcessEvent {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    ExtraStdout(usize, Vec<u8>),
    StdoutEnd,
    StderrEnd,
    ExtraStdoutEnd(usize),
    Exit(Option<i32>, Option<String>),
}

/// A module's state, made on the module's first use and dropped through its own vtable: a
/// program that never uses the module links none of its code, and none of its dependencies'.
#[derive(Default)]
pub(crate) struct LazyState(Option<Box<dyn std::any::Any>>);

impl LazyState {
    /// The state, if the module has made it.
    pub(crate) fn get<T: 'static>(&self) -> Option<&T> {
        self.0.as_ref().and_then(|state| state.downcast_ref())
    }

    /// The state, made now if the module has not made it.
    pub(crate) fn get_or_default<T: Default + 'static>(&mut self) -> &mut T {
        self.0
            .get_or_insert_with(|| Box::new(T::default()))
            .downcast_mut()
            .expect("a lazy state slot holds one module's state")
    }
}
