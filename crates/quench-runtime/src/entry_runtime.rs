//! One lifecycle for an engine entry, including modules instantiated in its realm.
use crate::{ExecutionMode, Host, MemoryPolicy, Runtime};

pub(crate) type ScalarEntryInitializer =
    for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>;

pub(crate) struct ScalarRealmProof {
    initialize: ScalarEntryInitializer,
}

impl ScalarRealmProof {
    pub(crate) fn new(initialize: ScalarEntryInitializer) -> Self {
        Self { initialize }
    }

    pub(crate) fn initialize(&self) -> ScalarEntryInitializer {
        self.initialize
    }
}

pub(crate) struct ValidatedProjection {
    program: std::rc::Rc<crate::ResidualProgram>,
    proof: Option<ScalarRealmProof>,
}

/// A compiled entry with its validation outcome retained across startup phases.
/// Only `prepare_entry` can create one; only its valid branch authorizes projection.
pub struct PreparedProgram {
    pub(crate) state: PreparedProgramState,
}

pub(crate) enum PreparedProgramState {
    Valid {
        program: std::rc::Rc<crate::ResidualProgram>,
        scalar_proof: ScalarProofState,
    },
    Invalid {
        program: std::rc::Rc<crate::ResidualProgram>,
        error: crate::JsError,
    },
}

pub(crate) enum ScalarProofState {
    Unchecked,
    Rejected,
    Accepted(crate::staged::scalar_realm::ScalarProof),
}

/// A closed-run attempt either completes or returns the prepared witness on decline.
pub enum ClosedScalarAttempt<E> {
    Completed(Result<crate::Value, E>),
    Declined(PreparedProgram),
}

impl ValidatedProjection {
    pub(crate) fn new(
        program: std::rc::Rc<crate::ResidualProgram>,
        proof: Option<ScalarRealmProof>,
    ) -> Self {
        Self { program, proof }
    }

    pub(crate) fn program(&self) -> &crate::ResidualProgram {
        &self.program
    }

    pub(crate) fn clone_program(&self) -> std::rc::Rc<crate::ResidualProgram> {
        self.program.clone()
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        std::rc::Rc<crate::ResidualProgram>,
        Option<ScalarRealmProof>,
    ) {
        (self.program, self.proof)
    }
}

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
    /// Consume a prepared entry while trying the closed scalar runner.
    /// A decline returns its witness for the ordinary VM continuation.
    #[cfg(not(stencil_build))]
    pub fn try_run_closed_scalar<S>(
        prepared: PreparedProgram,
        host: &mut S,
    ) -> ClosedScalarAttempt<S::Error>
    where
        S: crate::staged::scalar_realm::closed::io::ScalarHost,
    {
        closed_attempt(prepared, host)
    }

    /// End frontend work after a compiled entry's validation attempt.
    /// Invalid entries retain the error and cannot authorize projection.
    pub fn prepare_entry(
        program: impl Into<std::rc::Rc<crate::ResidualProgram>>,
    ) -> PreparedProgram {
        let program = program.into();
        let validation = program.validate_unless_proven();
        crate::host::phase_end(crate::host::PhaseEnd::ProgramPrepared);
        match validation {
            Ok(()) => PreparedProgram {
                state: PreparedProgramState::Valid {
                    program,
                    scalar_proof: ScalarProofState::Unchecked,
                },
            },
            Err(error) => PreparedProgram {
                state: PreparedProgramState::Invalid {
                    program,
                    error: crate::JsError::validation(error),
                },
            },
        }
    }

    /// Run a fully proven closed scalar entry without constructing a VM.
    /// `None` means preparation declined before any guest or host effects occurred.
    #[cfg(not(stencil_build))]
    pub fn run_closed_scalar<S>(
        program: &crate::ResidualProgram,
        host: &mut S,
    ) -> Option<Result<crate::Value, S::Error>>
    where
        S: crate::staged::scalar_realm::closed::io::ScalarHost,
    {
        let prepared = Self::prepare_entry(std::rc::Rc::new(program.clone()));
        match Self::try_run_closed_scalar(prepared, host) {
            ClosedScalarAttempt::Completed(result) => Some(result),
            ClosedScalarAttempt::Declined(_) => None,
        }
    }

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
        Self::with(
            || make(host),
            mode,
            memory,
            teardown,
            |runtime| run(runtime, prepared),
        )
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

#[cfg(not(stencil_build))]
fn closed_attempt<S: crate::staged::scalar_realm::closed::io::ScalarHost>(
    prepared: PreparedProgram,
    host: &mut S,
) -> ClosedScalarAttempt<S::Error> {
    match prepared.state {
        PreparedProgramState::Invalid { program, error } => {
            ClosedScalarAttempt::Declined(PreparedProgram {
                state: PreparedProgramState::Invalid { program, error },
            })
        }
        PreparedProgramState::Valid {
            program,
            scalar_proof,
        } => run_closed_attempt(program, scalar_proof, host),
    }
}

#[cfg(not(stencil_build))]
fn run_closed_attempt<S: crate::staged::scalar_realm::closed::io::ScalarHost>(
    program: std::rc::Rc<crate::ResidualProgram>,
    scalar_proof: ScalarProofState,
    host: &mut S,
) -> ClosedScalarAttempt<S::Error> {
    let proof = match scalar_proof {
        ScalarProofState::Unchecked => crate::staged::scalar_realm::prove_entry(program.clone()),
        ScalarProofState::Rejected => None,
        ScalarProofState::Accepted(proof) => Some(proof),
    };
    let Some(proof) = proof else {
        return decline(program, ScalarProofState::Rejected);
    };
    let Some(closed) = crate::staged::scalar_realm::closed::prepare_with_proof(&proof) else {
        return decline(program, ScalarProofState::Accepted(proof));
    };
    crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
    ClosedScalarAttempt::Completed(closed.execute(host))
}

fn decline<E>(
    program: std::rc::Rc<crate::ResidualProgram>,
    scalar_proof: ScalarProofState,
) -> ClosedScalarAttempt<E> {
    ClosedScalarAttempt::Declined(PreparedProgram {
        state: PreparedProgramState::Valid {
            program,
            scalar_proof,
        },
    })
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
