//! One-shot entries own construction and installation before lending a runtime to the host.
use super::*;
use crate::entry_runtime::{
    PreparedProgram, PreparedProgramState, ScalarProofState, ScalarRealmProof, ValidatedProjection,
};
use crate::{EntryRuntime, ExecutionMode, MemoryPolicy, Teardown};

/// Prepared validation and realm proof coupled to the exact program they authorize.
pub(crate) struct PreparedProjection {
    program: Rc<ResidualProgram>,
    result: Result<Option<ScalarRealmProof>, JsError>,
}

impl PreparedProjection {
    fn module_prepared(
        prepared: PreparedProgram,
        candidate: impl FnOnce() -> Option<crate::entry_runtime::ScalarEntryInitializer>,
    ) -> Self {
        match prepared.state {
            PreparedProgramState::Invalid { program, error } => Self {
                program,
                result: Err(error),
            },
            PreparedProgramState::Valid {
                program,
                scalar_proof,
            } => {
                let initializer = (!program.functions.is_empty()).then(candidate).flatten();
                let proof = initializer.and_then(|initialize| {
                    let admitted = match scalar_proof {
                        ScalarProofState::Unchecked => {
                            crate::staged::scalar_realm::prove_entry(program.clone()).is_some()
                        }
                        ScalarProofState::Rejected => false,
                        ScalarProofState::Accepted(proof) => proof.covers(&program),
                    };
                    admitted.then(|| ScalarRealmProof::new(initialize))
                });
                Self {
                    program,
                    result: Ok(proof),
                }
            }
        }
    }

    fn bare_prepared(
        prepared: PreparedProgram,
        host: &dyn Host,
        alias: &'static str,
        initialize: crate::entry_runtime::ScalarEntryInitializer,
    ) -> (Self, Option<crate::staged::scalar_realm::ScalarProof>) {
        match prepared.state {
            PreparedProgramState::Invalid { program, error } => (
                Self {
                    program,
                    result: Err(error),
                },
                None,
            ),
            PreparedProgramState::Valid { program, .. } => {
                let proof = (!program.functions.is_empty())
                    .then(|| {
                        crate::staged::scalar_realm::prove_bare_entry(program.clone(), host, alias)
                    })
                    .flatten();
                let initializer = proof.as_ref().map(|_| ScalarRealmProof::new(initialize));
                (
                    Self {
                        program,
                        result: Ok(initializer),
                    },
                    proof,
                )
            }
        }
    }

    fn validated(self) -> Result<ValidatedProjection, JsError> {
        Ok(ValidatedProjection::new(self.program, self.result?))
    }
}

/// A single-use borrow issued only while constructing an entry, before the VM has escaped.
pub(crate) struct FirstRealm<'a>(&'a mut Vm);

#[cfg(not(stencil_build))]
enum BareCliAttempt {
    Completed(Result<(), JsError>),
    Declined(PreparedProjection),
}

#[cfg(not(stencil_build))]
fn try_closed_bare_cli<S>(
    prepared: PreparedProjection,
    proof: Option<crate::staged::scalar_realm::ScalarProof>,
    teardown: Teardown,
    host: &mut S,
) -> BareCliAttempt
where
    S: crate::staged::scalar_realm::closed::io::BareScalarHost<Error = std::convert::Infallible>,
{
    if !matches!(teardown, Teardown::ProcessExit) {
        return BareCliAttempt::Declined(prepared);
    }
    let Some(proof) = proof.filter(|proof| proof.covers(&prepared.program)) else {
        return BareCliAttempt::Declined(prepared);
    };
    let Some(closed) = crate::staged::scalar_realm::closed::prepare_with_proof(&proof) else {
        return BareCliAttempt::Declined(prepared);
    };
    crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
    BareCliAttempt::Completed(match closed.execute_lua(host) {
        Ok(_) => Ok(()),
        Err(never) => match never {},
    })
}

impl<'a> FirstRealm<'a> {
    pub(crate) fn vm(&self) -> &Vm {
        self.0
    }

    pub(crate) fn into_vm(self) -> &'a mut Vm {
        self.0
    }
}

impl<H: Host> EntryRuntime<H> {
    /// Execute an owned chunk with host-provided globals and no job drain.
    pub fn run_bare(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Result<(), JsError> {
        let program = program.into();
        Self::with_prepared(
            host,
            program,
            |host| Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime, program| {
                FirstRealm(&mut runtime.vm).run_entry(program, RealmScope::Bare, false)
            },
        )
    }

    /// Execute a bare entry with a host-proven scalar bootstrap in place of the usual host
    /// statics initializer, while retaining the bare host globals and record bindings.
    pub fn run_projected_bare(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        alias: &'static str,
        initialize: for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
    ) -> Result<(), JsError> {
        let program = program.into();
        let prepared = EntryRuntime::<H>::prepare_entry(program);
        let (prepared, _) = PreparedProjection::bare_prepared(prepared, &host, alias, initialize);
        Self::with(
            || Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime| FirstRealm(&mut runtime.vm).run_bare_projected(prepared),
        )
    }

    /// Run a CLI bare entry in the closed Lua scalar executor when its proof and host mode admit it.
    /// A decline continues the same prepared entry through the ordinary bare VM path.
    #[cfg(not(stencil_build))]
    pub fn run_bare_scalar_cli(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        alias: &'static str,
        initialize: for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
    ) -> Result<(), JsError>
    where
        H: crate::staged::scalar_realm::closed::io::BareScalarHost<
                Error = std::convert::Infallible,
            >,
    {
        let program = program.into();
        let validated = EntryRuntime::<H>::prepare_entry(program);
        let (prepared, proof) =
            PreparedProjection::bare_prepared(validated, &host, alias, initialize);
        let mut host = host;
        let prepared = match try_closed_bare_cli(prepared, proof, teardown, &mut host) {
            BareCliAttempt::Completed(result) => return result,
            BareCliAttempt::Declined(prepared) => prepared,
        };
        Self::with(
            || Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime| FirstRealm(&mut runtime.vm).run_bare_projected(prepared),
        )
    }

    /// Instantiate a module without imports in its own core realm. The instance and its
    /// roots belong to this entry. Use a persistent runtime to supply existing imports.
    pub fn with_wasm_module<R>(
        host: H,
        module: &crate::WasmModule,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        run: impl FnOnce(&mut Runtime<H>, &crate::WasmInstance) -> Result<R, JsError>,
    ) -> Result<R, JsError> {
        Self::with_prepared(
            host,
            module,
            |host| Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime, module| {
                let instance = FirstRealm(&mut runtime.vm).instantiate(module)?;
                crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
                run(runtime, &instance)
            },
        )
    }

    /// Prepare the first program with access to the host alone. Only after the
    /// first execution attempt may the embedder use the VM to settle jobs or errors.
    pub fn with_deferred_entry<R, E>(
        host: H,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        prepare: impl FnOnce(&mut H) -> Result<ResidualProgram, E>,
        finish: impl FnOnce(&mut Runtime<H>, &ResidualProgram, Result<(), JsError>) -> Result<R, E>,
    ) -> Result<R, E> {
        Self::with_projected_entry(host, mode, memory, teardown, prepare, finish, |_| None)
    }

    /// Continue a previously prepared entry without validation or a second phase boundary.
    pub fn run_prepared_projected_entry<R, E>(
        host: H,
        prepared: PreparedProgram,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        finish: impl FnOnce(&mut Runtime<H>, &ResidualProgram, Result<(), JsError>) -> Result<R, E>,
        project: fn(
            &H,
        ) -> Option<
            for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
        >,
    ) -> Result<R, E> {
        let prepared = PreparedProjection::module_prepared(prepared, || project(&host));
        let program = prepared.program.clone();
        Self::with(
            || Runtime::new(host),
            mode,
            memory,
            teardown,
            |runtime| {
                let execution = FirstRealm(&mut runtime.vm).run_deferred_projected(prepared);
                finish(runtime, &program, execution)
            },
        )
    }

    /// Prepare an entry with the host alone, then run it with a realm projected for that
    /// program when the host supplies an initializer and the scalar proof accepts it.
    /// The projected initializer must install every host facility the entry will use.
    /// Neither it nor this entry may require another realm initialization step after
    /// the scalar realm is installed.
    pub fn with_projected_entry<R, E>(
        mut host: H,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        prepare: impl FnOnce(&mut H) -> Result<ResidualProgram, E>,
        finish: impl FnOnce(&mut Runtime<H>, &ResidualProgram, Result<(), JsError>) -> Result<R, E>,
        project: fn(
            &H,
        ) -> Option<
            for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
        >,
    ) -> Result<R, E> {
        let program = Rc::new(prepare(&mut host)?);
        let prepared = EntryRuntime::<H>::prepare_entry(program);
        Self::run_prepared_projected_entry(host, prepared, mode, memory, teardown, finish, project)
    }

    /// Execute a script in a new complete realm and drain its jobs.
    pub fn run_script(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Result<(), JsError> {
        let program = program.into();
        Self::with_prepared(
            host,
            program,
            |host| Runtime::new(host),
            mode,
            memory,
            teardown,
            |runtime, program| {
                FirstRealm(&mut runtime.vm).run_entry(program, RealmScope::Complete, true)
            },
        )
    }
}

impl<'a> FirstRealm<'a> {
    fn run_bare_projected(self, prepared: PreparedProjection) -> Result<(), JsError> {
        let prepared = prepared.validated()?;
        self.0.check_entry(prepared.program())?;
        let program = prepared.clone_program();
        let vm = self.install_prepared_projection(prepared, RealmScope::Bare)?;
        crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
        vm.run_main(&program, false).map(drop)
    }

    fn run_deferred_projected(self, prepared: PreparedProjection) -> Result<(), JsError> {
        let prepared = prepared.validated()?;
        self.0.check_entry(prepared.program())?;
        let program = prepared.clone_program();
        let vm = self.install_prepared_projection(prepared, RealmScope::Complete)?;
        if program.is_module() {
            crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
        }
        vm.run_main(&program, false).map(drop)
    }

    /// Runs an entry whose compilation and boot are over when its realm is installed.
    fn run_entry(
        self,
        program: Rc<ResidualProgram>,
        scope: RealmScope,
        drain: bool,
    ) -> Result<(), JsError> {
        let vm = self.installed(&program, scope)?;
        crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
        vm.run_main(&program, drain).map(drop)
    }

    /// The VM with `program` checked and its realm installed.
    fn installed(
        self,
        program: &Rc<ResidualProgram>,
        scope: RealmScope,
    ) -> Result<&'a mut Vm, JsError> {
        self.checked(program)?.install(program, scope)
    }

    fn checked(self, program: &ResidualProgram) -> Result<Self, JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.0.check_entry(program)?;
        Ok(self)
    }
}
