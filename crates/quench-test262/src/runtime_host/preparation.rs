//! Static preparation of a test case: harness, entry, declared modules and discovered source
//! enter one atom namespace, without executing guest code.

use quench_runtime::{ModuleSource, ResidualProgram, SourceKind};

use super::errors::{CompilationSite, NativePreparationError};
use super::native_units::compile_native_dependencies;
use super::{HARNESS_SCRIPT_NAME, Test262RuntimeHost, native_support};

/// Source and program artifacts of one case, prepared before any execution.
pub struct NativeCasePrograms {
    pub harness: Vec<ResidualProgram>,
    pub modules: Vec<(ModuleSource, ResidualProgram)>,
    pub source_requests: std::collections::BTreeMap<
        quench_runtime::NativeSourceKey,
        quench_runtime::NativeSourceCompilation,
    >,
    pub entry: ResidualProgram,
    pub entry_module: Option<ModuleSource>,
    /// Any of the harness, entry or declared modules can reach source first known at execution.
    pub requires_dynamic_source: bool,
}

/// Compiler-bound code and exact module inputs for one standalone test variant.
pub struct LinkedCasePrograms {
    pub harness: Vec<quench_runtime::NativeJsProgram>,
    pub modules: Vec<quench_runtime::NativeJsProgram>,
    pub entry: quench_runtime::NativeJsProgram,
    pub module_sources: Vec<ModuleSource>,
}

fn compile_harness_scripts(
    compiler: &mut quench_runtime::NativeJsCompiler,
    harness: &[&str],
) -> Result<Vec<ResidualProgram>, NativePreparationError> {
    harness
        .iter()
        .map(|script| {
            compiler
                .compile_script(script, HARNESS_SCRIPT_NAME, Default::default())
                .map_err(|diagnostics| NativePreparationError::Source {
                    site: CompilationSite::Harness,
                    diagnostics,
                })
        })
        .collect()
}

impl Test262RuntimeHost {
    /// Harness files are global Scripts evaluated in the test's realm before
    /// its entry, so modules the entry loads observe the same harness bindings.
    /// Prepare the same static graph for standalone linking and native-only
    /// verification. The caller supplies the runner's exact harness and source
    /// goal; this operation performs no guest execution.
    pub fn prepare_native_programs(
        &mut self,
        harness: &[&str],
        source: &str,
        name: &str,
        kind: SourceKind,
    ) -> Result<NativeCasePrograms, String> {
        self.prepare_native_programs_typed(harness, source, name, kind)
            .map_err(|error| error.to_string())
    }

    pub fn prepare_native_programs_typed(
        &mut self,
        harness: &[&str],
        source: &str,
        name: &str,
        kind: SourceKind,
    ) -> Result<NativeCasePrograms, NativePreparationError> {
        self.reset_module_inputs();
        let mut compiler = quench_runtime::NativeJsCompiler::new(false)
            .with_function_source_discovery()
            .with_global_script_source_discovery("$262", "evalScript");
        let scripts = compile_harness_scripts(&mut compiler, harness)?;
        let (entry_module, program) = self.compile_entry(&mut compiler, source, name, kind)?;
        let modules = compile_native_dependencies(self, &mut compiler, &program, name)?;
        let source_requests = compiler
            .compile_discovered_sources()
            .map_err(|error| format!("quench AOT source compilation: {error}"))?;
        let entry = compiler
            .finish(program)
            .map_err(|error| format!("quench AOT namespace: {error}"))?;
        let requires_dynamic_source =
            native_support::requires_dynamic_source(harness, source, kind, &modules);
        self.resolve_native_support(requires_dynamic_source);
        Ok(NativeCasePrograms {
            harness: scripts,
            modules,
            source_requests,
            entry,
            entry_module,
            requires_dynamic_source,
        })
    }

    /// Compiles the entry under its goal. A module entry is registered as a module input
    /// under its normalized name.
    fn compile_entry(
        &mut self,
        compiler: &mut quench_runtime::NativeJsCompiler,
        source: &str,
        name: &str,
        kind: SourceKind,
    ) -> Result<(Option<ModuleSource>, ResidualProgram), NativePreparationError> {
        let entry_module = (kind == SourceKind::Module).then(|| {
            ModuleSource::text(
                quench_runtime::normalized_module_name(name).into_owned(),
                source,
            )
        });
        let program = match kind {
            SourceKind::Module => {
                let module = entry_module.as_ref().expect("module source goal");
                self.native_module_sources
                    .insert(module.name.clone(), module.clone());
                compiler.compile_module_source(module)
            }
            SourceKind::Script => compiler.compile_script(source, name, Default::default()),
            SourceKind::Eval => {
                return Err(NativePreparationError::Other(
                    "quench AOT: eval source goal is not a static entry".into(),
                ));
            }
        }
        .map_err(|diagnostics| NativePreparationError::Source {
            site: CompilationSite::Entry,
            diagnostics,
        })?;
        Ok((entry_module, program))
    }
}
