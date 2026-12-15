use crate::modules::event_target_shared_vm::{Attrs, Key, Member, install_members};
use crate::modules::host_members::define_data;
use crate::modules::js::{call_method, get, node_state, set, set_checked};
use quench_runtime::{NativeContext, RootId, RootedError};
use std::path::{Path, PathBuf};

#[path = "module_shared_vm/builtins.rs"]
mod builtins;
#[path = "module_shared_vm/compile_cache.rs"]
mod compile_cache;
#[path = "module_shared_vm/extension_handlers.rs"]
mod extension_handlers;
#[path = "module_shared_vm/install.rs"]
mod install;
#[path = "module_shared_vm/package_lookup.rs"]
mod package_lookup;
#[path = "module_shared_vm/resolution_errors.rs"]
mod resolution_errors;
#[path = "module_shared_vm/search_paths.rs"]
mod search_paths;

use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use builtins::builtin_named;
pub(crate) use builtins::{BUILTIN_MODULES, is_builtin};
pub(crate) use compile_cache::{enable_compile_cache, flush_compile_cache, get_compile_cache_dir};
pub(crate) use extension_handlers::{extension_default, extensions, replaced_extension_handler};
use install::{
    install_builtin_names, install_compile_cache_functions, install_constants,
    install_module_loader, install_path_hooks, install_prototype_accessors,
    install_prototype_methods,
};
use package_lookup::{
    BasePathError, PackageBase, file_url_path, find_package_base, find_specifier_package,
    has_url_scheme, package_scope,
};
use resolution_errors::{invalid_url, invalid_url_scheme, module_not_found};
pub(crate) use search_paths::{
    global_paths, init_paths, install_global_paths, node_module_paths, node_search_paths,
    resolve_lookup_paths,
};

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let weak_map = get(context, global, "WeakMap")?;
    let parents = context.construct_rooted(weak_map, weak_map, &[])?;
    let module = context.host_constructor_with_data(
        crate::host::shared_vm::operation!("moduleConstruct"),
        parents,
    )?;
    name_function(context, module, "Module")?;
    crate::host::shared_vm::commonjs::attach_module_cache(context, module)?;
    set_checked(context, module, "Module", module, "install module.")?;
    let module_extensions = extensions(context)?;
    set_checked(
        context,
        module,
        "_extensions",
        module_extensions,
        "install module.",
    )?;
    let prototype = get(context, module, "prototype")?;
    install_prototype_accessors(context, module, prototype, parents)?;
    install_prototype_methods(context, prototype)?;
    install_builtin_names(context, module)?;
    install_module_loader(context, module)?;
    install_constants(context, module)?;
    install_compile_cache_functions(context, module)?;
    install_path_hooks(context, module)?;
    let resolve_filename =
        context.host_function(crate::host::shared_vm::operation!("_resolveFilename"))?;
    set_checked(
        context,
        module,
        "_resolveFilename",
        resolve_filename,
        "install module.",
    )?;
    let find_package_json =
        context.host_function(crate::host::shared_vm::operation!("findPackageJSON"))?;
    set_checked(
        context,
        module,
        "findPackageJSON",
        find_package_json,
        "install module.",
    )?;
    super::source_map_shared_vm::install(context, module, true)?;
    Ok(module)
}

fn name_function(
    context: &mut NativeContext<'_>,
    function: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let key = context.string_rooted("name");
    let name = context.string_rooted(name);
    define_data(
        context,
        function,
        &[(Key::Rooted(key), name)],
        Attrs::CONFIGURABLE,
    )
}

fn accessor(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    getter: RootId,
    setter: Option<RootId>,
) -> Result<(), RootedError> {
    let setter = match setter {
        Some(setter) => setter,
        None => context.undefined(),
    };
    let key = context.string_rooted(name);
    install_members(
        context,
        object,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        Attrs::of(&[]),
        &[getter, setter],
    )
}

pub(crate) fn construct(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = args
        .first()
        .copied()
        .filter(|id| !context.rooted_value(*id).is_some_and(|v| v.is_undefined()))
        .unwrap_or_else(|| context.string_rooted(""));
    set_checked(context, receiver, "id", id, "install module.")?;
    let path = crate::modules::path_shared_vm::host_dirname(context, id)?;
    set_checked(context, receiver, "path", path, "install module.")?;
    let exports = context.object_rooted()?;
    // Exports is an own data property even when a derived prototype defines a setter.
    let key = context.string_rooted("exports");
    define_data(
        context,
        receiver,
        &[(Key::Rooted(key), exports)],
        Attrs::ENUMERABLE,
    )?;
    let parent = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let parents = context.host_function_data()?;
    call_method(context, parents, "set", &[receiver, parent])?;
    register_child(context, receiver, parent)?;
    let filename = context.null();
    set_checked(context, receiver, "filename", filename, "install module.")?;
    let loaded = context.boolean(false);
    set_checked(context, receiver, "loaded", loaded, "install module.")?;
    let children = context.array_rooted(&[])?;
    set_checked(context, receiver, "children", children, "install module.")?;
    Ok(context.undefined())
}

/// Appends `receiver` to the parent's `children` when the parent has an array of them.
fn register_child(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    parent: RootId,
) -> Result<(), RootedError> {
    if !context
        .rooted_value(parent)
        .is_some_and(|v| !v.is_null() && !v.is_undefined())
    {
        return Ok(());
    }
    let children = get(context, parent, "children")?;
    if context.truthy_rooted(children)? {
        let global = context.global_root()?;
        let array = get(context, global, "Array")?;
        let prototype = get(context, array, "prototype")?;
        let push = get(context, prototype, "push")?;
        context.call_rooted(push, children, &[receiver])?;
    }
    Ok(())
}

pub(crate) fn constructor_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.host_function_data()
}

pub(crate) fn parent_get(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let parents = context.host_function_data()?;
    call_method(context, parents, "get", &[receiver])
}

pub(crate) fn parent_set(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let parent = args.first().copied().unwrap_or_else(|| context.undefined());
    let parents = context.host_function_data()?;
    call_method(context, parents, "set", &[receiver, parent])?;
    Ok(context.undefined())
}

pub(crate) fn require(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::require_for_module(context, receiver, args)
}

pub(crate) fn compile(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::compile_public(context, receiver, args)
}

pub(crate) fn find_package_json(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(specifier_value) = args.first().copied() else {
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::MISSING_ARGS,
            "The \"specifier\" argument must be specified",
        ));
    };
    let specifier = specifier_text(context, specifier_value)?;
    let base = base_text(context, args)?;
    let base_path = base_package(context, base.as_deref())?;
    let package_json = package_json_path(context, &specifier, base_path.as_ref())?;
    match package_json {
        Some(path) => {
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            Ok(context.string_rooted(&path.to_string_lossy()))
        }
        None => Ok(context.undefined()),
    }
}

/// The `specifier` argument as text; a symbol or an unconvertible value is a type error.
fn specifier_text(
    context: &mut NativeContext<'_>,
    specifier_value: RootId,
) -> Result<String, RootedError> {
    if context.is_symbol_rooted(specifier_value)? {
        return Err(super::util_shared_vm::argument_type_error(
            context,
            specifier_value,
            "specifier",
            "string",
        )?);
    }
    match context.to_string(specifier_value) {
        Ok(specifier) => Ok(specifier),
        Err(error) => {
            if let Some(exception) = error.exception {
                context.release_root(exception);
            }
            Err(super::util_shared_vm::argument_type_error(
                context,
                specifier_value,
                "specifier",
                "string",
            )?)
        }
    }
}

/// The optional `base` argument as text; `undefined` means none.
fn base_text(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<Option<String>, RootedError> {
    let Some(base_value) = args.get(1).copied() else {
        return Ok(None);
    };
    if context
        .rooted_value(base_value)
        .is_some_and(|value| value.is_undefined())
    {
        Ok(None)
    } else if let Some(base) = context.string_text(base_value)? {
        Ok(Some(base))
    } else if super::url_shared_vm::is_url_like(context, base_value)? {
        Ok(Some(context.to_string(base_value)?))
    } else {
        Err(super::util_shared_vm::argument_type_error(
            context, base_value, "base", "string",
        )?)
    }
}

/// The package base of a `base` string, failing as Node does for a bad URL.
fn base_package(
    context: &mut NativeContext<'_>,
    base: Option<&str>,
) -> Result<Option<PackageBase>, RootedError> {
    let Some(base) = base else {
        return Ok(None);
    };
    match find_package_base(base) {
        Ok(path) => Ok(Some(path)),
        Err(BasePathError::InvalidUrl) => Err(invalid_url(context)?),
        Err(BasePathError::InvalidScheme) => Err(invalid_url_scheme(context)?),
    }
}

/// The package.json that governs `specifier`, resolved from the base package.
fn package_json_path(
    context: &mut NativeContext<'_>,
    specifier: &str,
    base_path: Option<&PackageBase>,
) -> Result<Option<PathBuf>, RootedError> {
    if let Some(path) = file_url_path(specifier) {
        if !path.exists() {
            return Err(module_not_found(
                context,
                &path,
                base_path.map(|base| base.path.as_path()),
            )?);
        }
        return Ok(package_scope(&path));
    }
    if has_url_scheme(specifier) {
        return if specifier.starts_with(crate::host::shared_vm::FILE_SCHEME) {
            Err(invalid_url(context)?)
        } else {
            Err(invalid_url_scheme(context)?)
        };
    }
    find_specifier_package(context, specifier, base_path)
}

/// The file name `createRequire` receives: a file URL or an absolute path, as Node requires.
fn require_filename(context: &mut NativeContext<'_>, input: RootId) -> Result<String, RootedError> {
    // Node deliberately tests this URL-like shape before string coercion.
    // Getter order and exceptions here are outside the conversion catch.
    let url_like = super::url_shared_vm::is_url_like(context, input)?;
    let text = context.string_text(input)?;
    let relative = text
        .as_ref()
        .is_some_and(|text| !Path::new(text).is_absolute());
    if url_like || relative {
        return file_url_filename(context, input);
    }
    text.ok_or_else(|| invalid_filename(context, input))
}

/// Converts a file URL input to its path, mapping any failure to the Node argument error.
fn file_url_filename(
    context: &mut NativeContext<'_>,
    input: RootId,
) -> Result<String, RootedError> {
    let conversion = (|| {
        let text = context.to_string(input)?;
        let text = context.string_rooted(&text);
        let undefined = context.undefined();
        let filename = super::url_shared_vm::file_url_to_path(context, undefined, &[text])?;
        context.to_string(filename)
    })();
    match conversion {
        Ok(filename) => Ok(filename),
        Err(error) => {
            if let Some(exception) = error.exception {
                context.release_root(exception);
            }
            Err(invalid_filename(context, input))
        }
    }
}

/// The `ERR_INVALID_ARG_VALUE` error for a `createRequire` filename.
fn invalid_filename(context: &mut NativeContext<'_>, input: RootId) -> RootedError {
    match super::util_shared_vm::argument_value_error(
        context,
        input,
        "filename",
        "must be a file URL object, file URL string, or absolute path string",
    ) {
        Ok(error) | Err(error) => error,
    }
}

pub(crate) fn create_require(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| context.undefined());
    let filename = require_filename(context, input)?;
    // A trailing separator gives the require a directory, rather than its parent.
    let trailing_separator = filename.ends_with('/') || (cfg!(windows) && filename.ends_with('\\'));
    let filename = if trailing_separator {
        PathBuf::from(filename).join("noop.js")
    } else {
        PathBuf::from(filename)
    };
    crate::host::shared_vm::commonjs::create_require(context, &filename)
}

fn process_env(context: &mut NativeContext<'_>, name: &str) -> Result<Option<String>, RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let env = get(context, process, "env")?;
    let value = get(context, env, name)?;
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    context.to_string(value).map(Some)
}

/// `module.parent`'s deprecated accessors: DEP0144 once, under `--pending-deprecation` or
/// `NODE_PENDING_DEPRECATION=1`, then the accessor itself.
pub(crate) fn parent_deprecated(
    context: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let warned = get(context, data, "warned")?;
    let pending = node_state(context)
        .borrow()
        .exec_argv
        .iter()
        .any(|flag| flag == "--pending-deprecation")
        || process_env(context, "NODE_PENDING_DEPRECATION")?.as_deref() == Some("1");
    if pending && !context.has_own_property_rooted(warned, "done")? {
        let yes = context.boolean(true);
        set_checked(context, warned, "done", yes, "install module.")?;
        let global = context.global_root()?;
        let process = get(context, global, "process")?;
        let emit = get(context, process, "emitWarning")?;
        let message = context.string_rooted("module.parent is deprecated due to accuracy issues. Please use require.main to find program entry point instead.");
        let options = context.object_rooted()?;
        let kind = context.string_rooted("DeprecationWarning");
        set_checked(context, options, "type", kind, "install module.")?;
        let code = context.string_rooted("DEP0144");
        set_checked(context, options, "code", code, "install module.")?;
        context.call_rooted(emit, process, &[message, options])?;
    }
    let target = get(context, data, "target")?;
    context.call_rooted(target, this, args)
}

fn path_call(
    context: &mut NativeContext<'_>,
    name: &str,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path = crate::modules::path_shared_vm::module(context)?;
    let function = get(context, path, name)?;
    context.call_rooted(function, path, args)
}

pub(crate) fn load(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let module = context.host_function_data()?;
    let undefined = context.undefined();
    let request = args.first().copied().unwrap_or(undefined);
    let parent = args.get(1).copied().unwrap_or(undefined);
    if context.is_object_rooted(parent)? {
        let require = get(context, parent, "require")?;
        if context.is_callable_rooted(require)? {
            return context.call_rooted(require, parent, &[request]);
        }
    }
    let request_text = context.to_string(request)?;
    let request = context.string_rooted(&request_text);
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    if builtin_named(context, module, &request_text)? {
        let get_builtin = get(context, process, "getBuiltinModule")?;
        let bare =
            context.string_rooted(request_text.strip_prefix("node:").unwrap_or(&request_text));
        return context.call_rooted(get_builtin, process, &[bare]);
    }
    let cwd = get(context, process, "cwd")?;
    let directory = context.call_rooted(cwd, process, &[])?;
    let entry = context.string_rooted("__quench_module_load__.js");
    let entry = path_call(context, "resolve", &[directory, entry])?;
    let create = get(context, module, "createRequire")?;
    let require = context.call_rooted(create, module, &[entry])?;
    context.call_rooted(require, undefined, &[request])
}
