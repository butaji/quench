//! The `require` function: the trace events around a require, and the resolution and loading of a require's request.

use super::*;

pub(in crate::host::shared_vm) fn module_run_main(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(filename) = args.first().copied() else {
        return Err(RootedError::host("Module.runMain entry path is missing"));
    };
    let filename = context
        .string_text(filename)?
        .ok_or_else(|| RootedError::host("Module.runMain entry path is not a string"))?;
    run_main(context, Path::new(&filename))?;
    Ok(context.undefined())
}

/// Loads the entry file as the main module, which `Module.runMain` and the entry run both do.
pub(in crate::host::shared_vm) fn run_main(
    context: &mut Context<'_>,
    filename: &Path,
) -> Result<(), RootedError> {
    let goal = node_host(context)
        .commonjs_entry
        .as_ref()
        .map_or(EntryGoal::Node, |entry| entry.goal);
    let loaded = load(context, filename, None, goal)?;
    context.release_root(loaded);
    Ok(())
}

pub(in crate::host::shared_vm) fn require(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let parent = context.host_function_data()?;
    require_for_module(context, parent, args)
}

pub(crate) fn require_for_module(
    context: &mut Context<'_>,
    parent: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let requested = specifier(context, args, Request::Require)?;
    if node_state(context)
        .borrow()
        .loader
        .module_require_trace_active
    {
        return require_for_module_inner(context, parent, args);
    }
    if !module_require_subscribed(context) {
        return require_for_module_inner(context, parent, args);
    }
    let event = publish_require_start(context, parent, &requested)?;
    set_require_trace_active(context, true);
    let result = require_for_module_inner(context, parent, args);
    set_require_trace_active(context, false);
    finish_traced_require(context, event, result)
}

/// Whether a subscriber listens to `tracing:module.require:start`.
fn module_require_subscribed(context: &mut Context<'_>) -> bool {
    node_state(context)
        .borrow()
        .modules
        .diagnostics
        .channels
        .get("tracing:module.require:start")
        .is_some_and(|subscribers| !subscribers.is_empty())
}

/// Sets whether a traced require is publishing, which keeps the events it publishes untraced.
fn set_require_trace_active(context: &mut Context<'_>, active: bool) {
    node_state(context)
        .borrow_mut()
        .loader
        .module_require_trace_active = active;
}

/// Publishes `tracing:module.require:start` for a require of `requested` from `parent`, and
/// returns the event object that its end event reuses.
fn publish_require_start(
    context: &mut Context<'_>,
    parent: RootId,
    requested: &str,
) -> Result<RootId, RootedError> {
    let parent_filename = get(context, parent, "filename")?;
    let event = context.object_rooted()?;
    let requested_value = context.string_rooted(requested);
    set(context, event, "id", requested_value)?;
    context.release_root(requested_value);
    set(context, event, "parentFilename", parent_filename)?;
    context.release_root(parent_filename);
    set_require_trace_active(context, true);
    let start_publish = crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        "tracing:module.require:start",
        event,
    );
    set_require_trace_active(context, false);
    if let Err(error) = start_publish {
        context.release_root(event);
        return Err(error);
    }
    Ok(event)
}

/// Publishes a traced require's end: `result` on success, or its exception as `error` first.
/// The outcome is the require's own.
fn finish_traced_require(
    context: &mut Context<'_>,
    event: RootId,
    result: Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    match result {
        Ok(exports) => {
            set(context, event, "result", exports)?;
            set_require_trace_active(context, true);
            let end_publish = crate::modules::diagnostics_channel_shared_vm::publish_named(
                context,
                "tracing:module.require:end",
                event,
            );
            set_require_trace_active(context, false);
            context.release_root(event);
            end_publish?;
            Ok(exports)
        }
        Err(error) => {
            if let Some(exception) = error.exception {
                publish_require_error(context, event, exception)?;
            }
            set_require_trace_active(context, false);
            context.release_root(event);
            Err(error)
        }
    }
}

/// Publishes a failed traced require's `error` event with its `exception`, then its `end`.
fn publish_require_error(
    context: &mut Context<'_>,
    event: RootId,
    exception: RootId,
) -> Result<(), RootedError> {
    set(context, event, "error", exception)?;
    set_require_trace_active(context, true);
    let _ = crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        "tracing:module.require:error",
        event,
    );
    let _ = crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        "tracing:module.require:end",
        event,
    );
    Ok(())
}

/// The cache entry of `key` in the CommonJS cache, when one is set.
fn cached_entry(context: &mut Context<'_>, key: &str) -> Result<Option<RootId>, RootedError> {
    let cache = commonjs_cache(context)?;
    let cached = get(context, cache, key)?;
    Ok((!context
        .rooted_value(cached)
        .is_some_and(|value| value.is_undefined()))
    .then_some(cached))
}

/// Attaches `parent` to the cached module `cached` and returns its exports.
pub(super) fn attach_cached_exports(
    context: &mut Context<'_>,
    parent: RootId,
    cached: RootId,
) -> Result<RootId, RootedError> {
    transition_child(context, parent, cached, ChildTransition::Attach)?;
    get(context, cached, "exports")
}

/// A relative request answered from its parent's directory cache, when the file it names is
/// already loaded; a stale entry is removed, and the request then resolves afresh.
fn require_relative_cache_hit(
    context: &mut Context<'_>,
    parent: RootId,
    directory_cache: RootId,
    specifier: &str,
) -> Result<Option<RootId>, RootedError> {
    if context
        .rooted_value(directory_cache)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    let resolved = get(context, directory_cache, specifier)?;
    let Some(filename) = context.string_text(resolved)? else {
        return Ok(None);
    };
    record_hmr_load(context, Some(parent), Path::new(&filename), Some(specifier))?;
    let Some(cached) = cached_entry(context, &filename)? else {
        delete_relative_resolution(context, directory_cache, specifier)?;
        return Ok(None);
    };
    if node_state(context)
        .borrow()
        .apis
        .active_esm_requires
        .contains_key(&filename)
    {
        return load(context, Path::new(&filename), Some(parent), EntryGoal::Node).map(Some);
    }
    attach_cached_exports(context, parent, cached).map(Some)
}

/// A bare builtin's exports from the CommonJS cache, which the requesting module joins. The
/// `node:` spelling and internal requests bypass the cache (Node's explicit scheme).
fn cached_builtin_exports(
    context: &mut Context<'_>,
    parent: RootId,
    specifier: &str,
    requested: Option<BuiltinModule>,
) -> Result<Option<RootId>, RootedError> {
    if specifier.starts_with("node:") || specifier.starts_with("internal/") || requested.is_none() {
        return Ok(None);
    }
    match cached_entry(context, specifier)? {
        Some(cached) => attach_cached_exports(context, parent, cached).map(Some),
        None => Ok(None),
    }
}

/// `ERR_UNKNOWN_BUILTIN_MODULE` for a `node:` request that names no builtin.
fn unknown_builtin_error(
    context: &mut Context<'_>,
    specifier: &str,
) -> Result<RootedError, RootedError> {
    let message = format!("No such built-in module: {specifier}");
    let error = context.error_rooted(&message)?;
    let code = context.string_rooted(crate::modules::codes::UNKNOWN_BUILTIN_MODULE.as_str());
    set(context, error, "code", code)?;
    Ok(context.throw(error))
}

/// The exports of the builtin `require` named: the shared `process` module, or a builtin built
/// by its builder (cached, or uncached where the builtin keeps no cache entry).
fn builtin_module_exports(
    context: &mut Context<'_>,
    module: BuiltinModule,
    specifier: &str,
) -> Result<RootId, RootedError> {
    match (module, module.uncached_key(specifier)) {
        (BuiltinModule::Process, _) => match node_state(context).borrow().process.module {
            Some(root) => Ok(root),
            _ => Err(RootedError::host(
                "shared process module is not initialized",
            )),
        },
        (BuiltinModule::Internal("internal/histogram"), _) => {
            cached_builtin(context, BuiltinModule::PerfHooks)
        }
        (_, Some(key)) => uncached_builtin(context, key),
        (_, None) => cached_builtin(context, module),
    }
}

/// The exports of a request that names a builtin, or `None` when it names none. A `node:` request
/// must name one, and the realm internal is its own binding.
fn builtin_request_exports(
    context: &mut Context<'_>,
    specifier: &str,
    requested: Option<BuiltinModule>,
) -> Result<Option<RootId>, RootedError> {
    if specifier.starts_with("node:") && requested.is_none() {
        return Err(unknown_builtin_error(context, specifier)?);
    }
    if specifier == "internal/bootstrap/realm" && internals_exposed(context) {
        return crate::modules::js::memo(
            context,
            "\0native:internal/bootstrap/realm",
            crate::modules::bootstrap_realm_shared_vm::module,
        )
        .map(Some);
    }
    match requested {
        Some(module) => builtin_module_exports(context, module, specifier).map(Some),
        None => Ok(None),
    }
}

pub(super) fn require_for_module_inner(
    context: &mut Context<'_>,
    parent: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Require)?;
    let parent_path = get(context, parent, "path")?;
    let api = module_parent_api(context)?;
    let paths = get(context, api, "relativePaths")?;
    let map_get = get(context, api, "mapGet")?;
    let mut directory_cache = context.call_rooted(map_get, paths, &[parent_path])?;
    if let Some(exports) = require_relative_cache_hit(context, parent, directory_cache, &specifier)?
    {
        return Ok(exports);
    }
    let requested = requested_builtin(context, &specifier);
    if let Some(exports) = cached_builtin_exports(context, parent, &specifier, requested)? {
        return Ok(exports);
    }
    if let Some(exports) = builtin_request_exports(context, &specifier, requested)? {
        return Ok(exports);
    }
    let filename = resolve_filename(context, &specifier, parent)?;
    if context
        .rooted_value(directory_cache)
        .is_some_and(|value| value.is_undefined())
    {
        directory_cache = context.null_object_rooted()?;
        let map_set = get(context, api, "mapSet")?;
        context.call_rooted(map_set, paths, &[parent_path, directory_cache])?;
    }
    load_with_resolution(
        context,
        &filename,
        Some(parent),
        EntryGoal::Node,
        Some((directory_cache, &specifier)),
    )
}
