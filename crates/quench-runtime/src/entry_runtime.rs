//! One lifecycle for an engine entry, including modules instantiated in its realm.
use crate::{ExecutionMode, Host, MemoryPolicy, Runtime};

/// What becomes of an entry's runtime once the entry finishes.
#[derive(Clone, Copy)]
pub enum Teardown {
    /// Dropped: an embedding or a Worker's thread goes on after the entry.
    Free,
    /// Ended for the exit that follows (`Runtime::end_for_process_exit`): the CLI's process
    /// exits once its entry finishes.
    ProcessExit,
}

/// An entry's runtime, ended by its `Teardown` on every path out of the entry.
pub struct EntryRuntime<H: Host> {
    runtime: std::mem::ManuallyDrop<Runtime<H>>,
    teardown: Teardown,
}

impl<H: Host> EntryRuntime<H> {
    /// Apply the execution and heap policies before any program can run.
    pub fn new(
        mut runtime: Runtime<H>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Self {
        runtime.set_execution_mode(mode);
        runtime.set_memory_policy(memory);
        Self {
            runtime: std::mem::ManuallyDrop::new(runtime),
            teardown,
        }
    }
}

impl<H: Host> std::ops::Deref for EntryRuntime<H> {
    type Target = Runtime<H>;
    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl<H: Host> std::ops::DerefMut for EntryRuntime<H> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.runtime
    }
}

impl<H: Host> Drop for EntryRuntime<H> {
    fn drop(&mut self) {
        match self.teardown {
            // SAFETY: `runtime` is dropped once, here, and never used again.
            Teardown::Free => unsafe { std::mem::ManuallyDrop::drop(&mut self.runtime) },
            // SAFETY: `runtime` is ended once, here, and never used again.
            Teardown::ProcessExit => unsafe { Runtime::end_for_process_exit(&mut self.runtime) },
        }
    }
}
