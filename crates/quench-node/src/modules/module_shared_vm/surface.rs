//! The members of `Module` that a run reads only when a program names them: the builtin names,
//! `isBuiltin`, the loader functions, the compile-cache functions, the path hooks and the
//! resolution functions. They are one lazy group whose initializer installs all of them on the
//! first read of any one (`moduleSurfaceInitialize`), so a run that never reads them builds none.

use super::install::{
    install_builtin_names, install_compile_cache_functions, install_constants,
    install_loader_functions, install_path_hooks,
};
use super::*;

/// The members the group defines, in the order the initializer installs them.
const DEFERRED: &[&str] = &[
    "builtinModules",
    "isBuiltin",
    "createRequire",
    "_nodeModulePaths",
    "_stat",
    "constants",
    "enableCompileCache",
    "flushCompileCache",
    "getCompileCacheDir",
    "_initPaths",
    "_resolveLookupPaths",
    "_load",
    "_resolveFilename",
    "findPackageJSON",
];

/// Defines the deferred members of `module` as one lazy group. Each member is redefined by the
/// initializer, so a write to one of them materializes the group before it lands.
pub(super) fn define_deferred(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    let initializer =
        context.host_function_with_data(operation!("moduleSurfaceInitialize"), module)?;
    let keys: Vec<RootId> = DEFERRED.iter().map(|name| context.string_rooted(name)).collect();
    let members: Vec<(RootId, bool, bool)> = keys.iter().map(|&key| (key, true, true)).collect();
    context.define_lazy_members_rooted(module, &members, initializer)?;
    for key in keys {
        context.release_root(key);
    }
    context.release_root(initializer);
    Ok(())
}

/// The deferred group's initializer: installs every member of the group on `module`.
pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let module = context.host_function_data()?;
    install_builtin_names(context, module)?;
    install_loader_functions(context, module)?;
    install_constants(context, module)?;
    install_compile_cache_functions(context, module)?;
    install_path_hooks(context, module)?;
    super::install_resolution_functions(context, module)?;
    Ok(context.undefined())
}
