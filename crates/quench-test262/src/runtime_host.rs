//! Test262 capability adapter for the canonical shared runtime.

use std::path::Path;
use std::time::Instant;

use quench_runtime::{
    CapabilityId, Engine, ExecutionMode, Host, HostFunction, HostFunctionId, HostGlobal,
    ModuleSource, NativeContext, NativeImageSupport, RootId, RootedError, Runtime, SourceKind,
    SystemHost,
};

use crate::Test262Host;

mod errors;
mod execution;
mod native_support;
mod native_units;
mod preparation;
#[cfg(test)]
mod tests;
mod timers;

pub use errors::{CompilationSite, NativePreparationError};
pub use preparation::{LinkedCasePrograms, NativeCasePrograms};
use timers::{clear_timeout, set_timeout};

const TEST262_MODULE_SOURCE_SPECIFIER: &str = "<module source>";
const HARNESS_SCRIPT_NAME: &str = "<test262-harness>";

static HOST_GLOBALS: [HostGlobal; 2] = [
    HostGlobal {
        name: "$262",
        capability: CapabilityId::CreateRealm,
    },
    HostGlobal {
        name: "$262",
        capability: CapabilityId::IsHTMLDDA,
    },
];
static ASYNC_GLOBALS: [HostGlobal; 3] = [
    HOST_GLOBALS[0],
    HOST_GLOBALS[1],
    HostGlobal {
        name: "$DONE",
        capability: CapabilityId::Done,
    },
];

#[derive(Debug, Default)]
pub struct Test262RuntimeHost {
    async_test: bool,
    can_block: bool,
    done: Option<String>,
    /// The execution every case's runtime uses: the interpreter, or compiled (JIT) execution.
    execution_mode: ExecutionMode,
    /// An explicit support choice; absent, the program's source demands decide.
    native_request: Option<NativeImageSupport>,
    /// The support of the current case.
    native_support: NativeImageSupport,
    native_compilation: crate::NativeCompilation,
    native_variant: &'static str,
    timers: Vec<TestTimer>,
    next_timer_id: u64,
    native_module_sources: std::collections::BTreeMap<String, ModuleSource>,
    module_input_access: ModuleInputAccess,
    missing_module_input: Option<String>,
}

#[derive(Debug, Default)]
enum ModuleInputAccess {
    #[default]
    Filesystem,
    Embedded,
}

#[derive(Debug)]
struct TestTimer {
    id: u64,
    callback: RootId,
    args: Vec<RootId>,
    deadline: Instant,
}

impl Host for Test262RuntimeHost {
    fn write_line(&mut self, text: &str) {
        if let Some(error) = text.strip_prefix("Test262:AsyncTestFailure:") {
            self.done = Some(error.to_string());
            return;
        }
        if text == "Test262:AsyncTestComplete" {
            self.done = Some(String::new());
            return;
        }
        println!("{text}");
    }

    fn clock_millis(&mut self) -> f64 {
        SystemHost.clock_millis()
    }

    fn globals(&self) -> &'static [HostGlobal] {
        if self.async_test {
            &ASYNC_GLOBALS
        } else {
            &HOST_GLOBALS
        }
    }

    fn done(&mut self, text: Option<&str>) {
        self.done = Some(text.unwrap_or_default().to_string());
    }

    fn has_module_source(&self, module: &ModuleSource) -> bool {
        module.name == TEST262_MODULE_SOURCE_SPECIFIER
    }

    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile {
            can_block: self.can_block,
            ..quench_runtime::HostProfile::standard()
        }
    }

    fn functions(&self) -> &[HostFunction] {
        quench_runtime::host_functions![
            method "test262SetTimeout" (2) => set_timeout,
            method "test262ClearTimeout" (1) => clear_timeout,
        ]
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        if !context.host_as::<Test262RuntimeHost>().async_test {
            return Ok(());
        }
        let global = context.global_root()?;
        for (name, id) in [
            ("setTimeout", HostFunctionId(0)),
            ("clearTimeout", HostFunctionId(1)),
        ] {
            let key = context.string_rooted(name);
            let function = context.host_function(id)?;
            if !context.define_data_property_rooted(global, key, function, true, false, true)? {
                return Err(RootedError::host(format!("cannot install Test262 {name}")));
            }
        }
        Ok(())
    }

    fn resolve_dynamic_import(
        &mut self,
        referrer: &str,
        specifier: &str,
    ) -> Result<Option<ModuleSource>, quench_runtime::ModuleLoadError> {
        if specifier == TEST262_MODULE_SOURCE_SPECIFIER {
            return Ok(Some(ModuleSource::text(specifier, "")));
        }
        if !specifier.starts_with('.') {
            return Ok(None);
        }
        let referrer = Path::new(referrer);
        let path = referrer
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(specifier);
        let name = quench_runtime::normalized_module_name(&path.to_string_lossy()).into_owned();
        if let Some(module) = self.native_module_sources.get(&name) {
            return Ok(Some(module.clone()));
        }
        if matches!(self.module_input_access, ModuleInputAccess::Embedded) {
            if self.missing_module_input.is_none() {
                self.missing_module_input = Some(name.clone());
            }
            return Err(format!("native image has no module input: {name}").into());
        }
        let bytes =
            std::fs::read(&path).map_err(|error| format!("module {}: {error}", path.display()))?;
        Ok(Some(ModuleSource::from_bytes(
            path.display().to_string(),
            bytes,
        )))
    }
}

impl Test262RuntimeHost {
    pub fn new(execution_mode: ExecutionMode) -> Self {
        Self {
            execution_mode,
            ..Self::default()
        }
    }

    /// Clears the module inputs of the previous case: each case resolves modules from the
    /// filesystem unless its native image embeds them.
    fn reset_module_inputs(&mut self) {
        self.native_module_sources.clear();
        self.module_input_access = ModuleInputAccess::Filesystem;
        self.missing_module_input = None;
    }

    fn execute(&mut self, source: &str, name: &str) -> Result<(), String> {
        self.execute_kind(source, name, SourceKind::Script)
    }

    fn execute_kind(&mut self, source: &str, name: &str, kind: SourceKind) -> Result<(), String> {
        self.execute_after_harness(&[], source, name, kind)
    }
}

impl Test262Host for Test262RuntimeHost {
    fn configure(&mut self, metadata: &crate::TestMetadata) {
        self.async_test = metadata.is_async;
        self.can_block = metadata.can_block;
        self.native_support = self.native_request.unwrap_or_default();
        self.native_compilation = crate::NativeCompilation {
            dynamic_source: self.native_support.allows_dynamic_source(),
            ..Default::default()
        };
        self.native_variant = if metadata.is_module {
            "module"
        } else if metadata.is_raw {
            "raw"
        } else if metadata.only_strict {
            "strict"
        } else {
            "sloppy"
        };
    }

    fn native_compilation(&self) -> Option<&crate::NativeCompilation> {
        (self.execution_mode == ExecutionMode::NativeOnly).then_some(&self.native_compilation)
    }

    fn run_script(&mut self, source: &str) -> Result<(), String> {
        self.execute(source, "<test262>")
    }

    fn run_module_script(&mut self, source: &str) -> Result<(), String> {
        self.execute_kind(source, "<test262-module>", SourceKind::Module)
    }

    fn run_harnessed_script(
        &mut self,
        harness: &[&str],
        source: &str,
        strict: bool,
    ) -> Result<(), String> {
        self.execute_harnessed_script(harness, source, strict, "<test262>")
    }

    fn run_harnessed_script_at(
        &mut self,
        harness: &[&str],
        source: &str,
        strict: bool,
        path: &Path,
    ) -> Result<(), String> {
        self.execute_harnessed_script(harness, source, strict, &path.display().to_string())
    }

    fn run_harnessed_module(&mut self, harness: &[&str], source: &str) -> Result<(), String> {
        self.execute_after_harness(harness, source, "<test262-module>", SourceKind::Module)
    }

    fn run_harnessed_module_at(
        &mut self,
        harness: &[&str],
        source: &str,
        path: &Path,
    ) -> Result<(), String> {
        self.execute_after_harness(
            harness,
            source,
            &path.display().to_string(),
            SourceKind::Module,
        )
    }
}
