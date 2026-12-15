//! The installed surface of `Module`: its prototype accessors and methods, builtin names,
//! loader functions, constants and path hooks, each installed in the order Node observes.

use super::builtins::BUILTIN_MODULES;
use super::compile_cache::COMPILE_CACHE_STATUS;
use super::*;

/// `Module.prototype`'s `constructor` and `parent` accessors.
pub(super) fn install_prototype_accessors(
    context: &mut NativeContext<'_>,
    module: RootId,
    prototype: RootId,
    parents: RootId,
) -> Result<(), RootedError> {
    let constructor = context.host_function_with_data(
        crate::host::shared_vm::operation!("moduleConstructorGet"),
        module,
    )?;
    name_function(context, constructor, "get")?;
    accessor(context, prototype, "constructor", constructor, None)?;
    let (parent_get, parent_set, native_parent_set) = parent_accessors(context, parents)?;
    accessor(context, prototype, "parent", parent_get, Some(parent_set))?;
    crate::host::shared_vm::commonjs::register_module_parent_accessors(
        context,
        prototype,
        native_parent_set,
    )?;
    Ok(())
}

/// `module.parent`'s deprecated getter and setter, which share one warned flag so DEP0144 is
/// emitted once; also returns the native setter the commonjs loader registers.
fn parent_accessors(
    context: &mut NativeContext<'_>,
    parents: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let parent_get = context.host_function_with_data(
        crate::host::shared_vm::operation!("moduleParentGet"),
        parents,
    )?;
    let parent_set = context.host_function_with_data(
        crate::host::shared_vm::operation!("moduleParentSet"),
        parents,
    )?;
    let warned = context.null_object_rooted()?;
    let mut deprecated = Vec::new();
    for target in [parent_get, parent_set] {
        let data = context.null_object_rooted()?;
        set_checked(context, data, "target", target, "install module.")?;
        set_checked(context, data, "warned", warned, "install module.")?;
        deprecated.push(context.host_function_named_with_data(
            crate::host::shared_vm::operation!("moduleParentDeprecated"),
            "deprecated",
            data,
        )?);
    }
    Ok((deprecated[0], deprecated[1], parent_set))
}

/// `Module.prototype.require` and `_compile`.
pub(super) fn install_prototype_methods(
    context: &mut NativeContext<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "require",
            crate::host::shared_vm::operation!("moduleRequire"),
        ),
        (
            "_compile",
            crate::host::shared_vm::operation!("moduleCompile"),
        ),
    ] {
        let method = context.host_constructor(operation)?;
        name_function(context, method, name)?;
        set_checked(context, prototype, name, method, "install module.")?;
    }
    Ok(())
}

/// `module.builtinModules` (public names first, `node:` forms last) and `module.isBuiltin`.
pub(super) fn install_builtin_names(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    let names = BUILTIN_MODULES
        .iter()
        .copied()
        .filter(|name| !name.starts_with("node:"))
        .chain(
            BUILTIN_MODULES
                .iter()
                .copied()
                .filter(|name| name.starts_with("node:")),
        )
        .map(|name| context.string_rooted(name))
        .collect::<Vec<_>>();
    let names = context.array_rooted(&names)?;
    set_checked(context, module, "builtinModules", names, "install module.")?;
    let is_builtin = context.host_function(crate::host::shared_vm::operation!("isBuiltin"))?;
    set_checked(context, module, "isBuiltin", is_builtin, "install module.")
}

/// `createRequire`, `_nodeModulePaths`, `globalPaths`, `runMain` and `_stat`.
pub(super) fn install_module_loader(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    let create_require = context.host_function_named(
        crate::host::shared_vm::operation!("createRequire"),
        "createRequire",
    )?;
    let paths =
        context.host_function_named(crate::host::shared_vm::operation!("moduleNodePaths"), "")?;
    let stat = context.host_function(crate::host::shared_vm::operation!(
        "fsBindingInternalModuleStat",
    ))?;
    set_checked(context, module, "createRequire", create_require, "install module.")?;
    set_checked(context, module, "_nodeModulePaths", paths, "install module.")?;
    install_global_paths(context, module)?;
    let run_main = context.host_function(crate::host::shared_vm::operation!("moduleRunMain"))?;
    set_checked(context, module, "runMain", run_main, "install module.")?;
    set_checked(context, module, "_stat", stat, "install module.")
}

/// `module.constants`, whose `compileCacheStatus` holds the cache statuses.
pub(super) fn install_constants(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    let constants = context.object_rooted()?;
    let status = context.object_rooted()?;
    for (name, value) in COMPILE_CACHE_STATUS {
        let value = context.number(*value);
        set_checked(context, status, name, value, "install module.")?;
    }
    set_checked(context, constants, "compileCacheStatus", status, "install module.")?;
    set_checked(context, module, "constants", constants, "install module.")
}

/// The compile-cache functions of `module`.
pub(super) fn install_compile_cache_functions(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "enableCompileCache",
            crate::host::shared_vm::operation!("moduleEnableCompileCache"),
        ),
        (
            "flushCompileCache",
            crate::host::shared_vm::operation!("moduleFlushCompileCache"),
        ),
        (
            "getCompileCacheDir",
            crate::host::shared_vm::operation!("moduleGetCompileCacheDir"),
        ),
    ] {
        let function = context.host_function_named(operation, name)?;
        set_checked(context, module, name, function, "install module.")?;
    }
    Ok(())
}

/// The path hooks Node's loader calls back into: `_initPaths`, `_resolveLookupPaths` and
/// `_load`, each bound to the module.
pub(super) fn install_path_hooks(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "_initPaths",
            crate::host::shared_vm::operation!("moduleInitPaths"),
        ),
        (
            "_resolveLookupPaths",
            crate::host::shared_vm::operation!("moduleResolveLookupPaths"),
        ),
        ("_load", crate::host::shared_vm::operation!("moduleLoad")),
    ] {
        let function = context.host_function_named_with_data(operation, name, module)?;
        set_checked(context, module, name, function, "install module.")?;
    }
    Ok(())
}
