//! Case execution: runs a prepared or interpreted case, drains its jobs and timers, and
//! settles the host's runtime state whatever the outcome.

use std::path::Path;

use quench_runtime::{
    Engine, ExecutionMode, ExecutionRequest, ModuleSource, NativeJsProgram, ResidualProgram,
    Runtime, SourceKind,
};

use super::errors::{compile_failure, CompilationSite};
use super::native_units::{compile_native_unit, native_output_directory};
use super::{LinkedCasePrograms, ModuleInputAccess, Test262RuntimeHost, HARNESS_SCRIPT_NAME};

type NativeCatalog = std::collections::BTreeMap<
    quench_runtime::NativeSourceKey,
    Result<NativeJsProgram, quench_runtime::NativeSourceError>,
>;

/// Runs an async test's jobs and timers until its `$DONE` settles, or fails.
fn drain_async_jobs(
    runtime: &mut Runtime<Test262RuntimeHost>,
    program: &ResidualProgram,
) -> Result<(), String> {
    loop {
        runtime.run_jobs(program).map_err(|error| {
            format!(
                "quench runtime jobs: {}",
                runtime.format_error(program, &error)
            )
        })?;
        if let Some(error) = runtime.host_mut().done.clone() {
            if !error.is_empty() {
                return Err(format!("quench runtime async: {error}"));
            }
            break;
        }
        let Some(timer) = runtime.host_mut().take_next_timer() else {
            return Err("quench runtime async: $DONE was not called".into());
        };
        let args = timer.args;
        let queued = runtime.enqueue_rooted_job(timer.callback, &args);
        runtime.release_root(timer.callback);
        for arg in args {
            runtime.release_root(arg);
        }
        if !queued {
            return Err("quench runtime async: timer callback root expired".into());
        }
    }
    Ok(())
}

fn compile_native_scripts(
    host: &mut Test262RuntimeHost,
    programs: Vec<ResidualProgram>,
    output: Option<&Path>,
) -> Result<Vec<NativeJsProgram>, String> {
    programs
        .into_iter()
        .map(|program| compile_native_unit(program, &mut host.native_compilation, output))
        .collect()
}

/// Compiles each declared module and registers its source under the module's name.
fn compile_native_modules(
    host: &mut Test262RuntimeHost,
    dependencies: Vec<(ModuleSource, ResidualProgram)>,
    output: Option<&Path>,
) -> Result<Vec<NativeJsProgram>, String> {
    let mut modules = Vec::with_capacity(dependencies.len());
    for (source, program) in dependencies {
        modules.push(compile_native_unit(
            program,
            &mut host.native_compilation,
            output,
        )?);
        host.native_module_sources
            .insert(source.name.clone(), source);
    }
    Ok(modules)
}

fn compile_native_catalog(
    host: &mut Test262RuntimeHost,
    sources: std::collections::BTreeMap<
        quench_runtime::NativeSourceKey,
        quench_runtime::NativeSourceCompilation,
    >,
    output: Option<&Path>,
) -> Result<NativeCatalog, String> {
    let mut catalog = NativeCatalog::new();
    for (key, compiled) in sources {
        let artifact =
            match compiled {
                quench_runtime::NativeSourceCompilation::Program(program) => Ok(
                    compile_native_unit(program, &mut host.native_compilation, output)?,
                ),
                quench_runtime::NativeSourceCompilation::SyntaxError(message) => {
                    Err(quench_runtime::NativeSourceError::Syntax(message))
                }
            };
        catalog.insert(key, artifact);
    }
    Ok(catalog)
}

/// Dynamic source the runtime may request resolves through the compiled catalog only.
fn install_native_catalog(runtime: &mut Runtime<Test262RuntimeHost>, catalog: NativeCatalog) {
    if !catalog.is_empty() {
        runtime.set_native_program_resolver(move |name, parts| {
            let key = quench_runtime::NativeSourceKey::new(name, parts)?;
            catalog.get(&key).cloned().transpose()
        });
    }
}

impl Test262RuntimeHost {
    /// Runs one case against the host's current inputs; its runtime and per-case state are
    /// settled whatever the outcome.
    pub(super) fn execute_after_harness(
        &mut self,
        harness: &[&str],
        source: &str,
        name: &str,
        kind: SourceKind,
    ) -> Result<(), String> {
        self.done = None;
        self.reset_module_inputs();
        let execution_mode = self.execution_mode;
        let mut runtime = Runtime::new(std::mem::take(self));
        let runtime_mode = runtime.host_mut().runtime_execution_mode();
        runtime.set_execution_mode(runtime_mode);
        let result = Self::run_case(&mut runtime, harness, source, name, kind, execution_mode);
        self.finish_runtime(runtime, result)
    }

    fn run_case(
        runtime: &mut Runtime<Self>,
        harness: &[&str],
        source: &str,
        name: &str,
        kind: SourceKind,
        execution_mode: ExecutionMode,
    ) -> Result<(), String> {
        let program = if execution_mode == ExecutionMode::NativeOnly {
            Self::run_native_case(runtime, harness, source, name, kind)?
        } else {
            Self::run_interpreted_case(runtime, harness, source, name, kind)?
        };
        Self::drain_completion(runtime, &program)
    }

    fn run_interpreted_case(
        runtime: &mut Runtime<Self>,
        harness: &[&str],
        source: &str,
        name: &str,
        kind: SourceKind,
    ) -> Result<ResidualProgram, String> {
        let program = match kind {
            SourceKind::Script => Engine::specialize(source, name),
            SourceKind::Module => Engine::specialize_module_unspecialized(source, name),
            SourceKind::Eval => Engine::compile(ExecutionRequest { source, name, kind }),
        }
        .map_err(|errors| compile_failure(&errors, CompilationSite::Entry))?;
        let harness = harness
            .iter()
            .map(|script| (*script, HARNESS_SCRIPT_NAME))
            .collect::<Vec<_>>();
        runtime
            .execute_after_scripts(&harness, &program)
            .map_err(|error| {
                format!("quench runtime: {}", runtime.format_error(&program, &error))
            })?;
        Ok(program)
    }

    /// Runs the prepared static graph as compiled objects; dynamic source resolves through
    /// the catalog compiled beside them.
    fn run_native_case(
        runtime: &mut Runtime<Self>,
        harness: &[&str],
        source: &str,
        name: &str,
        kind: SourceKind,
    ) -> Result<ResidualProgram, String> {
        let prepared = Self::prepare_for_runtime(runtime, harness, source, name, kind)?;
        let program = prepared.entry.clone();
        let output = native_output_directory(name, runtime.host_mut().native_variant)?;
        let output = output.as_deref();
        let host = runtime.host_mut();
        let scripts = compile_native_scripts(host, prepared.harness, output)?;
        let modules = compile_native_modules(host, prepared.modules, output)?;
        let catalog = compile_native_catalog(host, prepared.source_requests, output)?;
        let native = compile_native_unit(program.clone(), &mut host.native_compilation, output)?;
        install_native_catalog(runtime, catalog);
        runtime
            .execute_native_module_graph(&scripts, &modules, &native)
            .map_err(|error| {
                format!("quench runtime: {}", runtime.format_error(&program, &error))
            })?;
        Ok(program)
    }

    fn drain_completion(
        runtime: &mut Runtime<Self>,
        program: &ResidualProgram,
    ) -> Result<(), String> {
        if runtime.host_mut().async_test {
            drain_async_jobs(runtime, program)?;
        }
        if program.is_module()
            && runtime
                .module_evaluation_pending(program)
                .map_err(|error| format!("quench runtime module: {error}"))?
        {
            return Err("quench runtime module: evaluation did not settle".into());
        }
        Ok(())
    }

    fn finish_runtime(
        &mut self,
        mut runtime: Runtime<Self>,
        result: Result<(), String>,
    ) -> Result<(), String> {
        for timer in runtime.host_mut().take_all_timers() {
            runtime.release_root(timer.callback);
            for arg in timer.args {
                runtime.release_root(arg);
            }
        }
        let missing = runtime.host_mut().missing_module_input.take();
        let rejections = runtime
            .native_execution_rejections()
            .saturating_add(u64::from(missing.is_some()));
        runtime.host_mut().native_compilation.rejections = rejections;
        *self = runtime.into_host();
        self.native_module_sources.clear();
        self.module_input_access = ModuleInputAccess::Filesystem;
        if rejections != 0 {
            Err(format!(
                "quench AOT capability rejection: {rejections} native code requests unavailable; outcome: {result:?}{}",
                missing
                    .map(|name| format!("; missing module: {name}"))
                    .unwrap_or_default()
            ))
        } else {
            result
        }
    }

    /// Execute compiler-bound objects through the same harness/job/completion
    /// contract as source-based verification. The host's execution mode selects
    /// strict native support or linked code plus the shared interpreter/JIT.
    /// Module inputs remain explicit in both modes; no filesystem fallback.
    pub fn execute_linked_programs(
        &mut self,
        graph: LinkedCasePrograms,
        resolver: impl Fn(
                &str,
                &[&str],
            )
                -> Result<Option<quench_runtime::NativeJsProgram>, quench_runtime::NativeSourceError>
            + 'static,
    ) -> Result<(), String> {
        self.execute_linked_programs_resolved(graph, Box::new(resolver))
    }

    // One SDK execution body serves every catalog. The resolver's concrete
    // closure type does not specialize VM construction or the completion loop.
    #[inline(never)]
    fn execute_linked_programs_resolved(
        &mut self,
        graph: LinkedCasePrograms,
        resolver: Box<quench_runtime::NativeProgramResolver>,
    ) -> Result<(), String> {
        self.done = None;
        let execution_mode = self.runtime_execution_mode();
        self.native_module_sources = graph
            .module_sources
            .into_iter()
            .map(|mut source| {
                source.name = quench_runtime::normalized_module_name(&source.name).into_owned();
                (source.name.clone(), source)
            })
            .collect();
        self.module_input_access = ModuleInputAccess::Embedded;
        self.missing_module_input = None;
        let mut runtime = Runtime::new(std::mem::take(self));
        runtime.set_execution_mode(execution_mode);
        runtime.set_native_program_resolver_boxed(resolver);
        let program = graph.entry.residual();
        let result = runtime
            .execute_native_module_graph(&graph.harness, &graph.modules, &graph.entry)
            .map_err(|error| format!("quench runtime: {}", runtime.format_error(program, &error)))
            .and_then(|_| Self::drain_completion(&mut runtime, program));
        self.finish_runtime(runtime, result)
    }

    pub(super) fn execute_harnessed_script(
        &mut self,
        harness: &[&str],
        source: &str,
        strict: bool,
        name: &str,
    ) -> Result<(), String> {
        let source = crate::script_source(source, strict);
        self.execute_after_harness(harness, &source, name, SourceKind::Script)
    }
}
