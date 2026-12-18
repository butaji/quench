//! CommonJS module records: the module parent API, the module cache, the child links and the module object each record holds.

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::codes::Code;

/// The Node-private parent API, captured once on first use. It is built in the startup
/// intrinsics, so a script that replaced a primordial before its first `require` does not
/// reach the builtins the loader calls. The weak keys preserve Node's private first-parent
/// relation independently of the mutable public module.parent projection.
pub(super) fn module_parent_api(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(api) = node_state(context).borrow().apis.module_parent_api {
        return Ok(api);
    }
    let api = context.with_startup_intrinsics(build_module_parent_api)?;
    let api = context.retain(api)?;
    node_state(context).borrow_mut().apis.module_parent_api = Some(api);
    Ok(api)
}

/// Builds the parent API's object: the first-parent map and the primordials the loader calls.
fn build_module_parent_api(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let constructor = get(context, global, "WeakMap")?;
    let map = context.construct_rooted(constructor, constructor, &[])?;
    let prototype = get(context, constructor, "prototype")?;
    let setter = get(context, prototype, "set")?;
    let api = context.null_object_rooted()?;
    set(context, api, "map", map)?;
    set(context, api, "set", setter)?;
    let array = get(context, global, "Array")?;
    let prototype = get(context, array, "prototype")?;
    for name in ["push", "join"] {
        let method = get(context, prototype, name)?;
        set(context, api, name, method)?;
    }
    let reflect = get(context, global, "Reflect")?;
    let delete = get(context, reflect, "deleteProperty")?;
    set(context, api, "deleteProperty", delete)?;
    let map_constructor = get(context, global, "Map")?;
    let paths = context.construct_rooted(map_constructor, map_constructor, &[])?;
    set(context, api, "relativePaths", paths)?;
    let prototype = get(context, map_constructor, "prototype")?;
    for (key, name) in [("mapGet", "get"), ("mapSet", "set")] {
        let method = get(context, prototype, name)?;
        set(context, api, key, method)?;
    }
    Ok(api)
}

pub(super) fn delete_relative_resolution(
    context: &mut Context<'_>,
    cache: RootId,
    specifier: &str,
) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    let delete = get(context, api, "deleteProperty")?;
    let key = context.string_rooted(specifier);
    let undefined = context.undefined();
    context.call_rooted(delete, undefined, &[cache, key])?;
    Ok(())
}

pub(crate) fn commonjs_cache(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    use crate::host::node_host::CommonJsCache;
    let shared = node_state(context);
    let owner = shared.borrow().loader.commonjs_cache;
    match owner {
        Some(CommonJsCache::Bootstrap(cache)) => Ok(cache),
        Some(CommonJsCache::Module(module)) => get(context, module, "_cache"),
        None => {
            let cache = context.null_object_rooted()?;
            let cache = context.retain(cache)?;
            shared.borrow_mut().loader.commonjs_cache = Some(CommonJsCache::Bootstrap(cache));
            Ok(cache)
        }
    }
}

pub(crate) fn attach_module_cache(
    context: &mut Context<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    use crate::host::node_host::CommonJsCache;
    let cache = commonjs_cache(context)?;
    set(context, module, "_cache", cache)?;
    let owner = context.retain(module)?;
    let previous = node_state(context)
        .borrow_mut()
        .loader
        .commonjs_cache
        .replace(CommonJsCache::Module(owner));
    if let Some(CommonJsCache::Bootstrap(root) | CommonJsCache::Module(root)) = previous {
        context.release_root(root);
    }
    Ok(())
}

/// Deletes the cache entry of a module whose load failed, as Node's loader does.
pub(super) fn remove_cached_module(
    context: &mut Context<'_>,
    cache: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    let delete = get(context, api, "deleteProperty")?;
    let key = context.string_rooted(name);
    let undefined = context.undefined();
    let deleted = context.call_rooted(delete, undefined, &[cache, key])?;
    if !context.truthy_rooted(deleted)? {
        let error = context.type_error_rooted(&format!(
            "Cannot delete property '{name}' of [object Object]"
        ))?;
        return Err(context.throw(error));
    }
    Ok(())
}

pub(super) fn first_module_parent(
    context: &mut Context<'_>,
    module: RootId,
) -> Result<RootId, RootedError> {
    let api = module_parent_api(context)?;
    let map = get(context, api, "map")?;
    context.weak_map_get_rooted(map, module)
}

pub(super) fn require_stack(
    context: &mut Context<'_>,
    parent: RootId,
) -> Result<RootId, RootedError> {
    let api = module_parent_api(context)?;
    let push = get(context, api, "push")?;
    let stack = context.array_rooted(&[])?;
    let mut cursor = parent;
    while context.truthy_rooted(cursor)? {
        let filename = get(context, cursor, "filename")?;
        let name = if context.truthy_rooted(filename)? {
            filename
        } else {
            get(context, cursor, "id")?
        };
        context.call_rooted(push, stack, &[name])?;
        cursor = first_module_parent(context, cursor)?;
    }
    Ok(stack)
}

pub(super) fn module_record(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
    is_main: bool,
) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let exports = context.object_rooted()?;
    set(context, module, "exports", exports)?;
    install_hot_handle(context, module, filename)?;
    let directory = set_module_identity(context, module, filename, parent, is_main)?;
    let parent_value = parent.unwrap_or_else(|| context.null());
    set_module_prototype(context, module, parent_value)?;
    if let Some(parent) = parent {
        record_first_parent(context, module, parent)?;
    }
    set_load_state(context, module, LoadState::Loading)?; // AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): insert the record as CJS enum Absent/Loading/Loaded/Failed with one load transition; derive module.loaded from it.
    let children = context.array_rooted(&[])?;
    set(context, module, "children", children)?;
    let paths = crate::modules::module_shared_vm::node_search_paths(directory)
        .map(|path| context.string_rooted(&path.to_string_lossy()))
        .collect::<Vec<_>>();
    let paths = context.array_rooted(&paths)?;
    set(context, module, "paths", paths)?;
    install_main_and_require(context, module, parent_value, is_main)?;
    Ok(module)
}

/// Records a child's first parent in the parent API's map. A root record has no first parent,
/// so it is not entered: the map's absent key reads as the root's `undefined`, which every
/// reader tests for truthiness only.
fn record_first_parent(
    context: &mut Context<'_>,
    module: RootId,
    parent: RootId,
) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    let map = get(context, api, "map")?;
    let setter = get(context, api, "set")?;
    context.call_rooted(setter, map, &[module, parent])?;
    Ok(())
}

/// `require.resolve` and `require.resolve.paths` for `module` (`makeRequireFunction`).
pub(super) fn install_resolve(
    context: &mut Context<'_>,
    require: RootId,
    module: RootId,
) -> Result<(), RootedError> {
    let resolve = context.host_function_with_data(operation!("resolve"), module)?;
    let paths =
        context.host_function_named_with_data(operation!("resolvePaths"), "paths", module)?;
    set(context, resolve, "paths", paths)?;
    set(context, require, "resolve", resolve)
}

pub(crate) fn create_require(
    context: &mut Context<'_>,
    filename: &Path,
) -> Result<RootId, RootedError> {
    let module = module_record(context, filename, None, false)?;
    get(context, module, "require")
}

pub(super) fn require_module_error(
    context: &mut Context<'_>,
    code: Code,
    message: &str,
) -> Result<RootedError, RootedError> {
    let error = context.error_rooted(message)?;
    crate::modules::node_errors_shared_vm::decorate_error(context, error, code)?;
    Ok(context.throw(error))
}

/// Throw a module-load failure as Node's coded error.
pub(super) fn throw_module_load_error(
    context: &mut Context<'_>,
    error: quench_runtime::ModuleLoadError,
) -> Result<RootedError, RootedError> {
    let exception = match error.kind {
        quench_runtime::ModuleLoadErrorKind::Error => context.error_rooted(&error.message)?,
        quench_runtime::ModuleLoadErrorKind::TypeError => {
            context.type_error_rooted(&error.message)?
        }
    };
    let code = error
        .code
        .and_then(crate::modules::node_errors_shared_vm::code_named);
    match (error.kind, code) {
        (_, None) => {}
        (quench_runtime::ModuleLoadErrorKind::Error, Some(code)) => {
            crate::modules::node_errors_shared_vm::decorate_error(context, exception, code)?
        }
        (quench_runtime::ModuleLoadErrorKind::TypeError, Some(code)) => {
            crate::modules::node_errors_shared_vm::decorate_type_error(context, exception, code)?
        }
    }
    Ok(context.throw(exception))
}
/// A change to a parent's `children`, as Node's loader makes it (`updateChildren`, a failed
/// load's unlink), by the array primordials its loader uses.
pub(super) enum ChildTransition {
    /// A new module's record joins its parent: appended without a search.
    Adopt,
    /// A loaded module joins a parent unless already among its children.
    Attach,
    /// The module leaves its parent's children.
    Detach,
}

pub(super) fn transition_child(
    context: &mut Context<'_>,
    parent: RootId,
    module: RootId,
    transition: ChildTransition,
) -> Result<(), RootedError> {
    use quench_runtime::ArrayPrimordial;
    let children = get(context, parent, "children")?;
    if !context.is_object_rooted(children)? {
        return Ok(());
    }
    let position = match transition {
        ChildTransition::Adopt => None,
        ChildTransition::Attach | ChildTransition::Detach => {
            let found =
                context.array_primordial_rooted(ArrayPrimordial::IndexOf, children, &[module])?;
            context
                .rooted_value(found)
                .and_then(|value| value.as_number())
                .filter(|&index| index >= 0.0)
        }
    };
    match (transition, position) {
        (ChildTransition::Adopt | ChildTransition::Attach, None) => {
            context.array_primordial_rooted(ArrayPrimordial::Push, children, &[module])?;
        }
        (ChildTransition::Detach, Some(index)) => {
            let start = context.number(index);
            let count = context.number(1.0);
            context.array_primordial_rooted(ArrayPrimordial::Splice, children, &[start, count])?;
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn set(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    if context.set_named_property_rooted(object, name, value)? {
        Ok(())
    } else {
        Err(RootedError::host(format!(
            "cannot set module property {name}"
        )))
    }
}

/// A CommonJS record's load lifecycle; the record's `loaded` property is derived from it.
#[derive(Clone, Copy)]
pub(super) enum LoadState {
    Loading,
    Loaded,
}

/// The one load transition: writes the record's `loaded` from its state.
pub(super) fn set_load_state(
    context: &mut Context<'_>,
    module: RootId,
    state: LoadState,
) -> Result<(), RootedError> {
    let loaded = context.boolean(matches!(state, LoadState::Loaded));
    set(context, module, "loaded", loaded)
}

/// Installs the record's hot-reload handle when the file is watched for hot replacement.
fn install_hot_handle(
    context: &mut Context<'_>,
    module: RootId,
    filename: &Path,
) -> Result<(), RootedError> {
    let hot = node_state(context).borrow().loader.hmr.is_some()
        && crate::host::hmr::HmrState::watches(filename);
    if hot {
        let hot = crate::host::hmr::create_hot(context, &filename.to_string_lossy())?;
        set(context, module, "hot", hot)?;
    }
    Ok(())
}

/// Sets the record's `id`, `filename` and `path`, returning the file's directory.
fn set_module_identity<'a>(
    context: &mut Context<'_>,
    module: RootId,
    filename: &'a Path,
    parent: Option<RootId>,
    is_main: bool,
) -> Result<&'a Path, RootedError> {
    let id = if parent.is_none() {
        if is_main { "." } else { "[eval]" }
    } else {
        filename
            .to_str()
            .ok_or_else(|| RootedError::host("module filename is not UTF-8"))?
    };
    let id = context.string_rooted(id);
    set(context, module, "id", id)?;
    let name = context.string_rooted(&filename.to_string_lossy());
    set(context, module, "filename", name)?;
    let directory = filename.parent().unwrap_or_else(|| Path::new("."));
    let path = context.string_rooted(&directory.to_string_lossy());
    set(context, module, "path", path)?;
    Ok(directory)
}

/// Links the record to the public Module prototype and records its parent in the parent map
/// `module.parent` reads, through the prototype's native setter.
fn set_module_prototype(
    context: &mut Context<'_>,
    module: RootId,
    parent: RootId,
) -> Result<(), RootedError> {
    let prototype = crate::modules::module_shared_vm::module_prototype(context)?;
    if !context.set_prototype_rooted(module, prototype)? {
        return Err(RootedError::host(
            "CommonJS module rejected the public Module prototype",
        ));
    }
    let parents = crate::modules::module_shared_vm::module_parents(context)?;
    let set_parent = get(context, parents, "set")?;
    context.call_rooted(set_parent, parents, &[module, parent])?;
    Ok(())
}

/// Makes the record the process `mainModule` when it is the entry, and gives it its `require`.
fn install_main_and_require(
    context: &mut Context<'_>,
    module: RootId,
    parent: RootId,
    is_main: bool,
) -> Result<(), RootedError> {
    let process = match node_state(context).borrow().process.module {
        Some(root) => root,
        _ => {
            return Err(RootedError::host(
                "shared process module is not initialized",
            ));
        }
    };
    if is_main
        && context
            .rooted_value(parent)
            .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        set(context, process, "mainModule", module)?;
    }
    let require = context.host_function_with_data(operation!("require"), module)?;
    install_resolve(context, require, module)?;
    let main = get(context, process, "mainModule")?;
    set(context, require, "main", main)?;
    let cache = commonjs_cache(context)?;
    set(context, require, "cache", cache)?;
    let extensions = crate::modules::module_shared_vm::extensions(context)?;
    set(context, require, "extensions", extensions)?;
    // An own property, defined rather than set: a set would read the prototype's `require`,
    // which is a lazy member that installs the whole prototype.
    let key = context.string_rooted("require");
    context.define_data_property_rooted(module, key, require, true, true, true)?;
    Ok(())
}
