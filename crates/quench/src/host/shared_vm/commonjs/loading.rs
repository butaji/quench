//! Loading a CommonJS module: its cache entry, its goal and its record, and the execution that ends the load.

use super::require_call::attach_cached_exports;
use super::*;

pub(super) fn load(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
    goal: EntryGoal,
) -> Result<RootId, RootedError> {
    load_with_resolution(context, filename, parent, goal, None)
}

pub(super) fn load_with_resolution(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
    goal: EntryGoal,
    resolution: Option<(RootId, &str)>,
) -> Result<RootId, RootedError> {
    record_hmr_load(
        context,
        parent,
        filename,
        resolution.map(|(_, specifier)| specifier),
    )?;
    let key = filename.to_string_lossy().into_owned();
    let active = node_state(context)
        .borrow()
        .apis
        .active_esm_requires
        .get(&key)
        .copied();
    if let Some(active) = active {
        return Err(active_esm_cycle_error(context, &key, active)?);
    }
    let cache = commonjs_cache(context)?;
    let cached = get(context, cache, &key)?;
    if !context
        .rooted_value(cached)
        .is_some_and(|value| value.is_undefined())
    {
        return attach_cached_module(context, parent, cached);
    }
    load_new_record(context, cache, &key, filename, parent, goal, resolution)
}

/// Loads a file with no record yet: creates its record, runs it, and undoes the link when the run
/// fails. The record leaves the in-flight ES set whatever the outcome.
fn load_new_record(
    context: &mut Context<'_>,
    cache: RootId,
    key: &str,
    filename: &Path,
    parent: Option<RootId>,
    goal: EntryGoal,
    resolution: Option<(RootId, &str)>,
) -> Result<RootId, RootedError> {
    let declared = load_declared_kind(context, goal, filename)?;
    let is_main = parent.is_none() && node_host(context).commonjs_entry.is_some();
    let module = module_record(context, filename, parent, is_main)?;
    bind_new_record(context, cache, key, module, parent, resolution)?;
    let source = ModuleSource {
        key,
        module,
        filename,
        parent,
        declared,
    };
    let handler = crate::modules::module_shared_vm::replaced_extension_handler(context, filename)?;
    let result = match handler {
        Some(handler) => run_extension_handler(context, handler, module, filename),
        None => execute_module(context, source),
    };
    release_active_esm_require(context, key);
    if result.is_err() {
        unwind_failed_load(context, cache, key, module, parent, resolution)?;
    }
    result
}

/// Releases the root retained for `key` when an ES module that was still loading was required.
fn release_active_esm_require(context: &mut Context<'_>, key: &str) {
    let retained = node_state(context)
        .borrow_mut()
        .apis
        .active_esm_requires
        .remove(key);
    if let Some(retained) = retained {
        context.release_root(retained);
    }
}

/// The error of a `require` of an ES module that is still loading from `active`: a cycle back to
/// it, naming the module that required it when there is one.
fn active_esm_cycle_error(
    context: &mut Context<'_>,
    key: &str,
    active: RootId,
) -> Result<RootedError, RootedError> {
    let mut message = format!("Cannot require() ES Module {key} in a cycle.");
    let parent = first_module_parent(context, active)?;
    if context.truthy_rooted(parent)? {
        let name = get(context, parent, "filename")?;
        message.push_str(&format!(" (from {})", context.to_string(name)?));
    }
    require_module_error(
        context,
        crate::modules::codes::REQUIRE_CYCLE_MODULE,
        &message,
    )
}

/// The exports of a module that is already loaded, which the requesting `parent` joins.
fn attach_cached_module(
    context: &mut Context<'_>,
    parent: Option<RootId>,
    cached: RootId,
) -> Result<RootId, RootedError> {
    match parent {
        Some(parent) => attach_cached_exports(context, parent, cached),
        None => get(context, cached, "exports"),
    }
}

/// The goal a load declares, as Node's loader reads it: the kind an image archived for the file,
/// else the file's own declaration. A load that is not a Node one is a script.
fn load_declared_kind(
    context: &mut Context<'_>,
    goal: EntryGoal,
    filename: &Path,
) -> Result<Option<quench_runtime::SourceKind>, RootedError> {
    let archived_kind = archived_source_kind(context, filename);
    match goal {
        EntryGoal::Node if archived_kind.is_some() => Ok(archived_kind),
        EntryGoal::Node => {
            declared_source_kind(&real_path_for_kind(filename).map_err(RootedError::host)?)
                .map_err(RootedError::host)
        }
        EntryGoal::CommonJs
        | EntryGoal::Module => Ok(Some(quench_runtime::SourceKind::Script)),
    }
}

/// The kind an image archived for `filename`, when it embeds the file.
#[cfg(feature = "native-execution")]
fn archived_source_kind(
    context: &mut Context<'_>,
    filename: &Path,
) -> Option<quench_runtime::SourceKind> {
    node_host(context)
        .embedded_module(filename)
        .map(|file| file.kind)
}

/// Without native execution no image archives a file's kind.
#[cfg(not(feature = "native-execution"))]
fn archived_source_kind(
    _context: &mut Context<'_>,
    _filename: &Path,
) -> Option<quench_runtime::SourceKind> {
    None
}

/// Links a new module record into its load: the `parent`'s children, the cache under `key`, and
/// the request's directory cache entry when it was resolved from one.
fn bind_new_record(
    context: &mut Context<'_>,
    cache: RootId,
    key: &str,
    module: RootId,
    parent: Option<RootId>,
    resolution: Option<(RootId, &str)>,
) -> Result<(), RootedError> {
    if let Some(parent) = parent {
        transition_child(context, parent, module, ChildTransition::Adopt)?;
    }
    context.assign_named_property_rooted(cache, key, module)?;
    if let Some((directory, specifier)) = resolution {
        let name = context.string_rooted(key);
        set(context, directory, specifier, name)?;
    }
    Ok(())
}

/// Undoes a failed load: its cache entry, its request's directory cache entry, and its link to
/// the `parent` that required it.
fn unwind_failed_load(
    context: &mut Context<'_>,
    cache: RootId,
    key: &str,
    module: RootId,
    parent: Option<RootId>,
    resolution: Option<(RootId, &str)>,
) -> Result<(), RootedError> {
    remove_cached_module(context, cache, key)?;
    if let Some((directory, specifier)) = resolution {
        delete_relative_resolution(context, directory, specifier)?;
    }
    if let Some(parent) = parent {
        transition_child(context, parent, module, ChildTransition::Detach)?;
    }
    Ok(())
}
