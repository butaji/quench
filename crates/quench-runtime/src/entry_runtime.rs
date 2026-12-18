//! One lifecycle for an engine entry, including modules instantiated in its realm.
use crate::{ExecutionMode, Host, MemoryPolicy, Runtime};

pub(crate) type ScalarEntryInitializer =
    for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>;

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
    /// Ends preparation before the VM is constructed for any one-shot entry.
    pub(crate) fn with_prepared<R, P>(
        host: H,
        prepared: P,
        make: impl FnOnce(H) -> Runtime<H>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        run: impl FnOnce(&mut Runtime<H>, P) -> R,
    ) -> R {
        crate::host::phase_end(crate::host::PhaseEnd::ProgramPrepared);
        Self::with(|| make(host), mode, memory, teardown, |runtime| {
            run(runtime, prepared)
        })
    }

    /// Construct and run the entry in the same scope. Pass the constructor so the
    /// caller passes only its captures across the call boundary, even without inlining.
    pub fn with<R>(
        make: impl FnOnce() -> Runtime<H>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        run: impl FnOnce(&mut Runtime<H>) -> R,
    ) -> R {
        let mut entry = Self::owned(make());
        entry.configure(mode, memory, teardown);
        run(&mut entry)
    }

    /// Apply the execution and heap policies before any program can run.
    pub fn new(
        runtime: Runtime<H>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Self {
        let mut entry = Self::owned(runtime);
        entry.configure(mode, memory, teardown);
        entry
    }

    fn owned(runtime: Runtime<H>) -> Self {
        Self {
            runtime: std::mem::ManuallyDrop::new(runtime),
            teardown: Teardown::Free,
        }
    }

    fn configure(&mut self, mode: ExecutionMode, memory: MemoryPolicy, teardown: Teardown) {
        self.set_execution_mode(mode);
        self.set_memory_policy(memory);
        // Keep ordinary drop semantics until both policies have been applied.
        self.teardown = teardown;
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
