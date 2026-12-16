//! Native compilation units: one AOT object per program, and the static dependency graph
//! whose modules feed them.

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

use quench_layers::engine::NativeJsProgramOps1 as _;
use quench_runtime::{Host, ModuleSource, ResidualProgram};

use super::Test262RuntimeHost;
use super::errors::{CompilationSite, NativePreparationError};

/// A declared module of the static graph and its compiled residual program.
pub(super) type NativeDependency = (ModuleSource, ResidualProgram);

pub(super) fn native_output_directory(
    name: &str,
    variant: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    let Some(root) = std::env::var_os("TEST262_AOT_OUTPUT_DIR") else {
        return Ok(None);
    };
    let suite = std::env::var_os("TEST262_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "tests/test262".into())
        .join("test");
    let path = Path::new(name);
    let relative = path
        .strip_prefix(&suite)
        .unwrap_or_else(|_| Path::new(path.file_name().unwrap_or_default()));
    let directory = std::path::PathBuf::from(root).join(relative).join(variant);
    std::fs::create_dir_all(&directory).map_err(|error| format!("quench AOT output: {error}"))?;
    Ok(Some(directory))
}

pub(super) fn compile_native_unit(
    program: quench_runtime::ResidualProgram,
    compilation: &mut crate::NativeCompilation,
    output: Option<&Path>,
) -> Result<quench_runtime::NativeJsProgram, String> {
    let name = format!("test262_unit_{}", compilation.units.len());
    let module = quench_layers::engine::lower_native_js_module(&program, &name, &quench_runtime::vm::native_code::NativeTarget::default())
        .map_err(|error| format!("quench AOT lowering: {error}"))?;
    let object = quench_layers::engine::emit_native_module(&name, module.functions, module.data, &quench_runtime::vm::native_code::NativeTarget::default(), None)
        .map_err(|error| format!("quench AOT object: {error}"))?;
    let object_bytes = object.len();
    let path = output.map(|directory| directory.join(format!("{name}.o")));
    if let Some(path) = &path {
        std::fs::write(path, object)
            .map_err(|error| format!("quench AOT object write: {error}"))?;
    }
    let functions = program.function_count();
    let native = quench_runtime::NativeJsProgram::compile_eager(program)
        .map_err(|error| format!("quench AOT publication: {error}"))?;
    compilation.units.push(crate::NativeCompiledUnit {
        functions,
        object_bytes,
        object: path,
    });
    Ok(native)
}

/// The module a declared request of `referrer` names, resolved by the host and under its
/// normalized name.
fn resolve_dependency(
    host: &mut Test262RuntimeHost,
    referrer: &str,
    source: &str,
) -> Result<quench_runtime::ModuleSource, NativePreparationError> {
    let Some(mut module) = host
        .resolve_dynamic_import(referrer, source)
        .map_err(|error| format!("quench AOT dependency resolution: {}", error.message))?
    else {
        return Err(format!(
            "quench AOT dependency unresolved: {} from {referrer}",
            source
        )
        .into());
    };
    module.name = quench_runtime::normalized_module_name(&module.name).into_owned();
    Ok(module)
}

/// Traverse only declared requests. Compilation neither executes guest code nor
/// guesses dynamic imports; every dependency enters the same atom namespace.
pub(super) fn compile_native_dependencies(
    host: &mut Test262RuntimeHost,
    compiler: &mut quench_runtime::NativeJsCompiler,
    entry: &ResidualProgram,
    name: &str,
) -> Result<Vec<NativeDependency>, NativePreparationError> {
    let mut seen = BTreeSet::from([quench_runtime::normalized_module_name(name).into_owned()]);
    let mut pending = VecDeque::from([(name.to_owned(), entry.module_requests().to_vec())]);
    let mut modules = Vec::new();
    while let Some((referrer, requests)) = pending.pop_front() {
        for request in requests {
            if request.phase == quench_runtime::ModuleRequestPhase::Source
                || request.module_type.as_deref().unwrap_or("javascript") != "javascript"
            {
                continue;
            }
            let module = resolve_dependency(host, &referrer, &request.source)?;
            if !seen.insert(module.name.clone()) {
                continue;
            }
            let program = compiler
                .compile_module_source(&module)
                .map_err(|diagnostics| NativePreparationError::Source {
                    site: CompilationSite::Dependency,
                    diagnostics,
                })?;
            pending.push_back((module.name.clone(), program.module_requests().to_vec()));
            modules.push((module, program));
        }
    }
    Ok(modules)
}
