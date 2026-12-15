//! Applying a polled update to the running program: each changed module is replaced by the
//! loader that loaded it, or the process restarts when that cannot be done consistently.

use super::AcceptCallback;
use super::accept::{ModuleSystem, accept_plan, rejected};
use super::graph::with_state;
use super::hot::{dispose, set_active};
use super::object::release;
use super::watch::Update;
use crate::host::NodeHost;
use crate::host::shared_vm::operation;
use crate::modules::js::{Context, node_host, node_state};
use quench_runtime::{RootId, RootedError};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A frozen image cannot admit a new version of filesystem source.
const SOURCE_REPLACEMENT_UNAVAILABLE: &str =
    "native guest code required: hot module replacement is unavailable";

/// The compiled name, `import.meta.hot` and importers' hot objects of an ES module.
type EsmInputs = (String, Option<RootId>, Vec<(Option<RootId>, Vec<String>)>);

/// The event loop's HMR poll: apply each stable edit, or restart the process for one that
/// cannot be applied. Whether an update ran guest code.
pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
        return if runtime
            .host_mut()
            .shared_state()
            .borrow()
            .loader
            .hmr
            .is_some()
        {
            Err(SOURCE_REPLACEMENT_UNAVAILABLE.into())
        } else {
            Ok(false)
        };
    }
    let shared_state = runtime.host_mut().shared_state();
    let update = shared_state
        .borrow_mut()
        .loader
        .hmr
        .as_mut()
        .and_then(|state| state.poll(Instant::now()));
    let changed = match update {
        None => return Ok(false),
        Some(Update::Restart) => return Err(restart_process()),
        Some(Update::Replace(changed)) => changed,
    };
    apply_changed(runtime, program, changed)
}

/// Applies a poll's changed files in order. A failed or rejected one restarts the process,
/// and so does any failure within a batch, since later edits may depend on it.
fn apply_changed(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    changed: Vec<PathBuf>,
) -> Result<bool, String> {
    let batch = changed.len() > 1;
    for path in changed {
        match apply(runtime, program, &path) {
            Ok(true) => eprintln!("quench HMR: updated {}", path.display()),
            Ok(false) => return Err(restart_process()),
            Err(error) => {
                eprintln!(
                    "quench HMR: update of {} failed; the prior module stays loaded: {error}",
                    path.display()
                );
                // Later edits of one batch may depend on the one that failed.
                if batch {
                    return Err(restart_process());
                }
            }
        }
    }
    Ok(true)
}

/// Replace this process with the same invocation, for an edit it cannot apply in place.
fn restart_process() -> String {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    let executable = match crate::shared_run::current_executable() {
        Ok(executable) => executable,
        Err(error) => return error.to_string(),
    };
    let mut command = std::process::Command::new(executable);
    command.args(std::env::args_os().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.exec().to_string()
    }
    #[cfg(not(unix))]
    match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => error.to_string(),
    }
}

fn apply(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    path: &Path,
) -> Result<bool, String> {
    let operation = runtime
        .host_function(operation!("hmrApply"))
        .map_err(|error| runtime.format_error(program, &error.error))?;
    let receiver = runtime.root(quench_runtime::Value::UNDEFINED);
    let path = runtime.string_rooted(&path.to_string_lossy());
    let result = runtime.call_rooted(operation, receiver, &[path]);
    for root in [operation, receiver, path] {
        runtime.release_root(root);
    }
    match result {
        Ok(result) => {
            let applied = runtime
                .rooted_value(result)
                .and_then(|value| value.as_bool())
                == Some(true);
            runtime.release_root(result);
            Ok(applied)
        }
        Err(error) => {
            let message = runtime.format_error(program, &error.error);
            if let Some(exception) = error.exception {
                runtime.release_root(exception);
            }
            Err(message)
        }
    }
}

/// `hmrApply(path)`: replace one changed module by the loader that loaded it; false when
/// the update is not accepted and the process restarts instead.
pub(crate) fn apply_operation(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
        return Err(RootedError::host(SOURCE_REPLACEMENT_UNAVAILABLE));
    }
    let path = match args.first() {
        Some(path) => context.string_text(*path)?.map(PathBuf::from),
        None => None,
    }
    .ok_or_else(|| RootedError::host("hmrApply expects a path"))?;
    let applied = if crate::host::shared_vm::commonjs::hmr_loaded(context, &path)? {
        crate::host::shared_vm::commonjs::hmr_replace(context, &path)?
    } else {
        replace_es_module(context, &path)?
    };
    Ok(context.boolean(applied))
}

/// The ES module at `path` evaluated again under its compiled name.
fn replace_es_module(context: &mut Context<'_>, path: &Path) -> Result<bool, RootedError> {
    let Some((name, hot, importers)) = esm_update_inputs(context, path) else {
        return Ok(false);
    };
    let Some(plan) = accept_plan(context, ModuleSystem::Module, hot, &importers)? else {
        return Ok(false);
    };
    let module = compile_replacement(context, path, name)?;
    if !dispose_replaced(context, path, hot)? {
        return Ok(false);
    }
    let dependencies = with_state(context, |state| {
        state.replace_esm_hot(path, None);
        state.take_dependencies(path)
    });
    let replaced = context.replace_module_sync_rooted(&module, &plan.callbacks);
    settle_replacement(
        context,
        path,
        hot,
        dependencies,
        replaced,
        plan.importer_hots,
    )
}

/// The inputs of replacing the ES module at `path`, when the graph knows it as one.
fn esm_update_inputs(context: &mut Context<'_>, path: &Path) -> Option<EsmInputs> {
    let shared_state = node_state(context);
    let state = shared_state.borrow();
    let state = state.loader.hmr.as_ref()?;
    let name = state.source_name(path)?.to_owned();
    let importers = state
        .importers(path)
        .into_iter()
        .map(|(importer, specifiers)| (state.esm_hot(&importer), specifiers))
        .collect();
    Some((name, state.esm_hot(path), importers))
}

/// The ES module at `path`, compiled from its current bytes under `name`.
fn compile_replacement(
    context: &mut Context<'_>,
    path: &Path,
    name: String,
) -> Result<quench_runtime::ModuleSource, RootedError> {
    let bytes = std::fs::read(path)
        .map_err(|error| RootedError::host(format!("{}: {error}", path.display())))?;
    node_host(context)
        .module_source(path, name, bytes)
        .map_err(|error| RootedError::host(error.message))
}

/// Disposes the replaced module's hot object, carrying its `data` to the replacement. False
/// when the module rejects the update by then.
fn dispose_replaced(
    context: &mut Context<'_>,
    path: &Path,
    hot: Option<RootId>,
) -> Result<bool, RootedError> {
    let Some(hot) = hot else {
        return Ok(true);
    };
    let data = dispose(context, hot)?;
    if rejected(context, hot)? {
        return Ok(false);
    }
    set_active(context, hot, false)?;
    let data = context.retain(data)?;
    let shared_state = node_state(context);
    let previous = shared_state
        .borrow_mut()
        .loader
        .hmr
        .as_mut()
        .and_then(|state| state.replace_carried_data(path, Some(data)));
    release(context, previous);
    Ok(true)
}

/// Settles a replacement the runtime attempted: an installed one stands unless a module
/// involved rejects it, and a failed or unaccepted one is undone.
fn settle_replacement(
    context: &mut Context<'_>,
    path: &Path,
    hot: Option<RootId>,
    dependencies: FxHashMap<PathBuf, FxHashSet<String>>,
    replaced: Result<Option<RootId>, RootedError>,
    importer_hots: Vec<RootId>,
) -> Result<bool, RootedError> {
    match replaced {
        Ok(Some(_)) => accepted_replacement(context, path, hot, importer_hots),
        failed => {
            undo_replacement(context, path, hot, dependencies)?;
            failed.map(|_| false)
        }
    }
}

/// A replacement the runtime installed: the old hot object is released, and the update
/// stands unless the new module or an importer rejects it.
fn accepted_replacement(
    context: &mut Context<'_>,
    path: &Path,
    hot: Option<RootId>,
    importer_hots: Vec<RootId>,
) -> Result<bool, RootedError> {
    release(context, hot);
    let data = with_state(context, |state| state.replace_carried_data(path, None));
    release(context, data);
    let replacement = with_state(context, |state| state.esm_hot(path));
    let mut accepted = true;
    for hot in replacement.into_iter().chain(importer_hots) {
        accepted &= !rejected(context, hot)?;
    }
    Ok(accepted)
}

/// Undoes a replacement that did not stand: the prior module's dependencies come back, its
/// hot object is reinstated and active again, and the carried data is dropped.
fn undo_replacement(
    context: &mut Context<'_>,
    path: &Path,
    hot: Option<RootId>,
    dependencies: FxHashMap<PathBuf, FxHashSet<String>>,
) -> Result<(), RootedError> {
    let (replacement, data) = with_state(context, |state| {
        state.restore_dependencies(path, dependencies);
        (
            state.replace_esm_hot(path, hot),
            state.replace_carried_data(path, None),
        )
    });
    release(context, replacement);
    release(context, data);
    match hot {
        Some(hot) => set_active(context, hot, true),
        None => Ok(()),
    }
}

/// Run accept callbacks with a replaced module's new exports or namespace.
pub(crate) fn invoke_accept_callbacks(
    context: &mut Context<'_>,
    callbacks: &[AcceptCallback],
    updated: RootId,
) -> Result<(), RootedError> {
    let receiver = context.undefined();
    for callback in callbacks {
        let argument = match &callback.arguments {
            quench_runtime::ModuleAcceptArguments::Namespace => updated,
            quench_runtime::ModuleAcceptArguments::NamespaceArray {
                length,
                updated_indices,
            } => {
                let mut values = vec![receiver; *length];
                for &index in updated_indices {
                    values[index] = updated;
                }
                context.array_rooted(&values)?
            }
        };
        let result = context.call_rooted(callback.callback, receiver, &[argument])?;
        context.release_root(result);
    }
    Ok(())
}
