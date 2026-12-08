//! CommonJS module records: the module parent API, the module cache, the child links and the module object each record holds.

use super::*;

/// Captured once by bootstrap's first module, before preloads or guest code.
/// The weak keys preserve Node's private first-parent relation independently of
/// the mutable public module.parent projection.
pub(super) fn module_parent_api(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(api) = node_state(context).borrow().module_parent_api {
        return Ok(api);
    }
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
    let api = context.retain(api)?;
    node_state(context).borrow_mut().module_parent_api = Some(api);
    Ok(api)
}

/// Records the public CJS module prototype while the `node:module` builtin is
/// being initialized. CommonJS module records created after this point inherit
/// the real Module prototype, so `module.parent` goes through its getter and
/// setter instead of being shadowed by an own data property.
pub(crate) fn register_module_parent_accessors(
    context: &mut Context<'_>,
    prototype: RootId,
    native_parent_setter: RootId,
) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    set(context, api, "modulePrototype", prototype)?;
    set(context, api, "moduleParentSetter", native_parent_setter)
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
    let owner = shared.borrow().commonjs_cache;
    match owner {
        Some(CommonJsCache::Bootstrap(cache)) => Ok(cache),
        Some(CommonJsCache::Module(module)) => get(context, module, "_cache"),
        None => {
            let cache = context.null_object_rooted()?;
            let cache = context.retain(cache)?;
            shared.borrow_mut().commonjs_cache = Some(CommonJsCache::Bootstrap(cache));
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
    let parent = parent.unwrap_or_else(|| context.null());
    let api = module_parent_api(context)?;
    set_module_prototype(context, module, api, parent)?;
    let map = get(context, api, "map")?;
    let setter = get(context, api, "set")?;
    context.call_rooted(setter, map, &[module, parent])?;
    let loaded = context.boolean(false); // AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): insert the record as CJS enum Absent/Loading/Loaded/Failed with one load transition; derive module.loaded from it.
    set(context, module, "loaded", loaded)?;
    let children = context.array_rooted(&[])?;
    set(context, module, "children", children)?;
    let paths = crate::modules::module_shared_vm::node_search_paths(directory)
        .map(|path| context.string_rooted(&path.to_string_lossy()))
        .collect::<Vec<_>>();
    let paths = context.array_rooted(&paths)?;
    set(context, module, "paths", paths)?;
    install_main_and_require(context, module, parent, is_main)?;
    Ok(module)
}

/// `require.resolve` and `require.resolve.paths` for `module` (`makeRequireFunction`).
pub(super) fn install_resolve(
    context: &mut Context<'_>,
    require: RootId,
    module: RootId,
) -> Result<(), RootedError> {
    let resolve =
        context.host_function_with_data(crate::host::shared_vm::operation!("resolve"), module)?;
    let paths = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("resolvePaths"),
        "paths",
        module,
    )?;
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
    code: &'static str,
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
    match (error.kind, error.code) {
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
pub(super) enum ChildTransition {
    Attach,
    Detach,
}

/// Node's `updateChildren`: a module attaches to its parent's `children` unless already there
/// (`ArrayPrototypeIncludes`, run as the intrinsic: every cached `require` checks it), and a
/// detached one leaves its place.
pub(super) fn transition_child(
    context: &mut Context<'_>,
    parent: RootId,
    module: RootId,
    transition: ChildTransition,
) -> Result<(), RootedError> {
    let children = get(context, parent, "children")?;
    match transition {
        ChildTransition::Attach if context.array_includes_rooted(children, module)? => Ok(()),
        ChildTransition::Attach => {
            let length = children_length(context, children)?;
            set(context, children, &length.to_string(), module)
        }
        ChildTransition::Detach => detach_child(context, children, module),
    }
}

fn children_length(context: &mut Context<'_>, children: RootId) -> Result<usize, RootedError> {
    let length = get(context, children, "length")?;
    context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .map(|length| length as usize)
        .ok_or_else(|| RootedError::host("invalid module children length"))
}

/// Removes `module` from `children`, closing its gap.
fn detach_child(
    context: &mut Context<'_>,
    children: RootId,
    module: RootId,
) -> Result<(), RootedError> {
    let length = children_length(context, children)?;
    let mut position = None;
    for index in 0..length {
        let child = get(context, children, &index.to_string())?;
        if context.rooted_value(child) == context.rooted_value(module) {
            position = Some(index);
            break;
        }
    }
    let Some(position) = position else {
        return Ok(());
    };
    for index in position..length - 1 {
        let next = get(context, children, &(index + 1).to_string())?;
        set(context, children, &index.to_string(), next)?;
    }
    let length = context.number((length - 1) as f64);
    set(context, children, "length", length)
}

pub(super) fn set(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if context.set_property_rooted(object, key, value, object)? {
        Ok(())
    } else {
        Err(RootedError::host(format!(
            "cannot set module property {name}"
        )))
    }
}

/// Installs the record's hot-reload handle when the file is watched for hot replacement.
fn install_hot_handle(
    context: &mut Context<'_>,
    module: RootId,
    filename: &Path,
) -> Result<(), RootedError> {
    let hot =
        node_state(context).borrow().hmr.is_some() && crate::host::hmr::HmrState::watches(filename);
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
        if is_main {
            "."
        } else {
            "[eval]"
        }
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

/// Links the record's prototype to the public Module prototype, else sets its `parent` directly.
fn set_module_prototype(
    context: &mut Context<'_>,
    module: RootId,
    api: RootId,
    parent: RootId,
) -> Result<(), RootedError> {
    let module_prototype = get(context, api, "modulePrototype")?;
    if context.is_object_rooted(module_prototype)? {
        if !context.set_prototype_rooted(module, module_prototype)? {
            context.release_root(module_prototype);
            return Err(RootedError::host(
                "CommonJS module rejected the public Module prototype",
            ));
        }
        let parent_setter = get(context, api, "moduleParentSetter")?;
        let set_parent = context.call_rooted(parent_setter, module, &[parent]);
        context.release_root(parent_setter);
        set_parent?;
    } else {
        set(context, module, "parent", parent)?;
    }
    context.release_root(module_prototype);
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
    let require =
        context.host_function_with_data(crate::host::shared_vm::operation!("require"), module)?;
    install_resolve(context, require, module)?;
    let main = get(context, process, "mainModule")?;
    set(context, require, "main", main)?;
    let cache = commonjs_cache(context)?;
    set(context, require, "cache", cache)?;
    let extensions = crate::modules::module_shared_vm::extensions(context)?;
    set(context, require, "extensions", extensions)?;
    set(context, module, "require", require)?;
    Ok(())
}
