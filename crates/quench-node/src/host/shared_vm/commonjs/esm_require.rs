//! `require` of an ES module: its synchronous evaluation, the errors of a graph that cannot run synchronously, and its namespace exports.

use super::*;

pub(super) fn require_es_module(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
) -> Result<RootId, RootedError> {
    let namespace = evaluate_required_module(context, filename, parent)?;
    namespace_exports(context, namespace)
}

/// The source of the ES module `filename` for `require`, as the host resolves it. A TypeScript
/// file in `node_modules` is refused.
fn resolve_required_source(
    context: &mut Context<'_>,
    filename: &Path,
) -> Result<quench_runtime::ModuleSource, RootedError> {
    if super::super::esm_errors::node_modules_typescript(filename) {
        let error =
            super::super::esm_errors::type_stripping_unsupported(&filename.to_string_lossy());
        return Err(throw_module_load_error(context, error)?);
    }
    let url = url::Url::from_file_path(filename)
        .map_err(|_| RootedError::host("invalid ES module filename"))?;
    match node_host(context).resolve_module_request(&filename.to_string_lossy(), url.as_str(), true) {
        Ok(module) => module.ok_or_else(|| RootedError::host("ES module source unavailable")),
        Err(error) => Err(throw_module_load_error(context, error)?),
    }
}

/// Evaluates the ES module `filename` synchronously for `require`, giving its namespace, or the
/// error of a graph that cannot run synchronously.
fn evaluate_required_module(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
) -> Result<RootId, RootedError> {
    let module = resolve_required_source(context, filename)?;
    match context.evaluate_module_sync_rooted(&module)? {
        quench_runtime::SynchronousModule::Namespace(namespace) => Ok(namespace),
        quench_runtime::SynchronousModule::AsyncGraph => {
            Err(async_graph_error(context, filename, parent)?)
        }
        quench_runtime::SynchronousModule::Evaluating => {
            Err(cycle_error(context, filename, parent)?)
        }
    }
}

/// `ERR_REQUIRE_ASYNC_MODULE` for a `require` of an ES module graph with top-level await, with
/// the require stack it came through.
fn async_graph_error(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let mut units = format!("require() cannot be used on an ESM graph with top-level await. Use import() instead. To see where the top-level await comes from, use --experimental-print-required-tla.\nRequired module: {}", filename.display()).encode_utf16().collect::<Vec<_>>();
    let stack = parent
        .map(|parent| require_stack(context, parent))
        .transpose()?;
    if let Some(stack) = stack {
        append_require_stack(context, &mut units, stack)?;
    }
    let error = context.error_rooted("")?;
    let message = context.string_units_rooted(&units);
    context.assign_named_property_rooted(error, quench_runtime::static_name!("message"), message)?;
    crate::modules::node_errors_shared_vm::decorate_error(
        context,
        error,
        crate::modules::codes::REQUIRE_ASYNC_MODULE,
    )?;
    if let Some(stack) = stack {
        let key = context.string_rooted("requireStack");
        context.define_data_property_rooted(error, key, stack, true, false, true)?;
    }
    Ok(context.throw(error))
}

/// Appends the require stack's lines to an async-graph message, when the stack has any.
fn append_require_stack(
    context: &mut Context<'_>,
    units: &mut Vec<u16>,
    stack: RootId,
) -> Result<(), RootedError> {
    let length = get(context, stack, "length")?;
    if context.truthy_rooted(length)? {
        let api = module_parent_api(context)?;
        let join = get(context, api, "join")?;
        let separator = context.string_rooted("\n- ");
        let joined = context.call_rooted(join, stack, &[separator])?;
        units.extend("\nRequire stack:\n- ".encode_utf16());
        units.extend(context.to_string_code_units(joined)?);
    }
    Ok(())
}

/// `ERR_REQUIRE_CYCLE_MODULE` for a `require` of an ES module that is already evaluating, naming
/// the requiring module when there is one.
fn cycle_error(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let mut message = format!(
        "Cannot require() ES Module {} in a cycle.",
        filename.display()
    );
    if let Some(parent) = parent {
        let name = get(context, parent, "filename")?;
        message.push_str(&format!(" (from {})", context.to_string(name)?));
    }
    message.push_str(" A cycle involving require(esm) is not allowed to maintain invariants mandated by the ECMAScript specification. Try making at least part of the dependency in the graph lazily loaded.");
    require_module_error(
        context,
        crate::modules::codes::REQUIRE_CYCLE_MODULE,
        &message,
    )
}

/// The value `require` gives an ES module's namespace: its `module.exports` export when it has
/// one, else the namespace itself, with `__esModule` set when it has a default and no marker.
fn namespace_exports(context: &mut Context<'_>, namespace: RootId) -> Result<RootId, RootedError> {
    let key = context.string_rooted("module.exports");
    if context.has_property_rooted(namespace, key)? {
        return context.get_property_rooted(namespace, key);
    }
    let default = context.string_rooted("default");
    let marker = context.string_rooted("__esModule");
    if context.has_property_rooted(namespace, default)?
        && !context.has_property_rooted(namespace, marker)?
    {
        let yes = context.boolean(true);
        context.module_namespace_with_export_rooted(namespace, "__esModule", yes)
    } else {
        Ok(namespace)
    }
}
/// `require` of an ES module: `module` is active until `load_with_resolution` finishes, so a
/// cycle back to it is the error Node reports.
pub(super) fn load_es_module(
    context: &mut Context<'_>,
    key: &str,
    module: RootId,
    filename: &Path,
    parent: Option<RootId>,
) -> Result<RootId, RootedError> {
    let retained = context.retain(module)?;
    node_state(context)
        .borrow_mut()
        .apis
        .active_esm_requires
        .insert(key.to_owned(), retained);
    let exports = require_es_module(context, filename, parent)?;
    set(context, module, "exports", exports)?;
    set_load_state(context, module, LoadState::Loaded)?;
    Ok(exports)
}
