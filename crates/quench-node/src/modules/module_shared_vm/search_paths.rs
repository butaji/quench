//! Module search paths: the `node_modules` chain of a directory, the global paths from the
//! environment and the executable, and the lookup paths `Module._resolveLookupPaths` gives.

use super::builtins::builtin_named;
use super::*;
use std::path::Path;
use crate::modules::js::{Outcome, set};

/// One projection of ancestor search directories, shared with CJS module records.
pub(crate) fn node_search_paths(directory: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    directory
        .ancestors()
        .filter(|path| path.file_name().is_none_or(|name| name != "node_modules"))
        .map(|path| path.join("node_modules"))
}

/// Node's `modulePaths` (lib/internal/modules/cjs/loader.js `initPaths`): `NODE_PATH`'s
/// entries as given, then `$HOME/.node_modules`, `$HOME/.node_libraries` and
/// `$PREFIX/lib/node`, the executable being `$PREFIX/bin/node`. Bare requires search them after
/// the requester's `node_modules` chain; `Module.globalPaths` is a copy.
pub(crate) fn global_paths() -> Vec<PathBuf> {
    let node_path = std::env::var_os("NODE_PATH").unwrap_or_default();
    let mut paths: Vec<PathBuf> = std::env::split_paths(&node_path)
        .filter(|path| !path.as_os_str().is_empty())
        .collect();
    if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        let home = std::path::absolute(home).unwrap_or_default();
        paths.extend([home.join(".node_modules"), home.join(".node_libraries")]);
    }
    let executable = crate::shared_run::executable_path().unwrap_or_default();
    let prefix = executable
        .ancestors()
        .nth(EXECUTABLE_PREFIX_DEPTH)
        .unwrap_or_else(|| Path::new("/"));
    paths.push(prefix.join("lib").join("node"));
    paths
}

/// Bind the module facade to this process before guest code can observe it.
pub(crate) fn install_global_paths(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    let paths = global_paths()
        .iter()
        .map(|path| context.string_rooted(&path.to_string_lossy()))
        .collect::<Vec<_>>();
    let paths = context.array_rooted(&paths)?;
    set(context, module, "globalPaths", paths)
}

/// `$PREFIX/bin/node`: the prefix is the executable's second ancestor.
const EXECUTABLE_PREFIX_DEPTH: usize = 2;

pub(crate) fn node_module_paths(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| context.undefined());
    let path = crate::modules::path_shared_vm::module(context)?;
    let resolve = get(context, path, "resolve")?;
    let resolved = context.call_rooted(resolve, path, &[input])?;
    let resolved = context.to_string(resolved)?;
    let roots = node_search_paths(Path::new(&resolved))
        .map(|path| context.string_rooted(&path.to_string_lossy()))
        .collect::<Vec<_>>();
    context.array_rooted(&roots)
}

/// `Module._initPaths()`: `globalPaths` from `HOME`, `NODE_PATH` and the executable's prefix.
pub(crate) fn init_paths(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let module = context.host_function_data()?;
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let exec_path = get(context, process, "execPath")?;
    let (up, lib, node) = (
        context.string_rooted(".."),
        context.string_rooted("lib"),
        context.string_rooted("node"),
    );
    let mut paths = vec![path_call(
        context,
        "resolve",
        &[exec_path, up, up, lib, node],
    )?];
    if let Some(home) = process_env(context, "HOME")?.filter(|home| !home.is_empty()) {
        let home_paths = home_module_paths(context, &home)?;
        paths.splice(0..0, home_paths);
    }
    if let Some(node_path) = process_env(context, "NODE_PATH")?.filter(|path| !path.is_empty()) {
        let entries = node_path_entries(context, &node_path);
        paths.splice(0..0, entries);
    }
    let paths = context.array_rooted(&paths)?;
    set(context, module, "globalPaths", paths)?;
    Ok(context.undefined())
}

/// `$HOME/.node_modules` and `$HOME/.node_libraries`, resolved from `home`.
fn home_module_paths(
    context: &mut NativeContext<'_>,
    home: &str,
) -> Result<[RootId; 2], RootedError> {
    let home = context.string_rooted(home);
    let modules = context.string_rooted(".node_modules");
    let libraries = context.string_rooted(".node_libraries");
    let first = path_call(context, "resolve", &[home, modules])?;
    let second = path_call(context, "resolve", &[home, libraries])?;
    Ok([first, second])
}

/// The `NODE_PATH` entries, split on the platform's delimiter, without empty ones.
fn node_path_entries(context: &mut NativeContext<'_>, node_path: &str) -> Vec<RootId> {
    let delimiter = if cfg!(windows) { ';' } else { ':' };
    node_path
        .split(delimiter)
        .filter(|part| !part.is_empty())
        .map(|part| context.string_rooted(part))
        .collect()
}

/// `Module._resolveLookupPaths(request, parent)`.
pub(crate) fn resolve_lookup_paths(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let module = context.host_function_data()?;
    let undefined = context.undefined();
    let request = args.first().copied().unwrap_or(undefined);
    let parent = args.get(1).copied().unwrap_or(undefined);
    let request = context.to_string(request)?;
    let relative = is_relative_request(&request);
    if !relative && builtin_named(context, module, &request)? {
        return Ok(context.null());
    }
    let parent_object = context.is_object_rooted(parent)?;
    if relative {
        relative_lookup_paths(context, parent, parent_object)
    } else {
        bare_lookup_paths(context, module, parent, parent_object)
    }
}

/// `.`, `..`, `./…` and `../…` (and `.\…` on Windows) are relative requests.
fn is_relative_request(request: &str) -> bool {
    let mut characters = request.chars();
    characters.next() == Some('.')
        && (matches!(characters.next(), None | Some('.') | Some('/'))
            || (cfg!(windows) && request.starts_with(".\\")))
}

/// A bare request's lookup paths: the parent's own `paths`, then `globalPaths`; null when
/// there are none.
fn bare_lookup_paths(
    context: &mut NativeContext<'_>,
    module: RootId,
    parent: RootId,
    parent_object: bool,
) -> Outcome {
    let global_paths = get(context, module, "globalPaths")?;
    let mut paths = Vec::new();
    if parent_object {
        let parent_paths = get(context, parent, "paths")?;
        if context.is_object_rooted(parent_paths)? {
            paths.extend(context.array_like_values_rooted(parent_paths)?);
        }
    }
    paths.extend(context.array_like_values_rooted(global_paths)?);
    if paths.is_empty() {
        Ok(context.null())
    } else {
        context.array_rooted(&paths)
    }
}

/// A relative request's lookup paths: the directory of the parent's file, or `.` when the
/// parent has no id or filename.
fn relative_lookup_paths(
    context: &mut NativeContext<'_>,
    parent: RootId,
    parent_object: bool,
) -> Outcome {
    let (id, filename) = if parent_object {
        (
            get(context, parent, "id")?,
            get(context, parent, "filename")?,
        )
    } else {
        let undefined = context.undefined();
        (undefined, undefined)
    };
    if !parent_object || !context.truthy_rooted(id)? || !context.truthy_rooted(filename)? {
        let here = context.string_rooted(".");
        return context.array_rooted(&[here]);
    }
    let directory = path_call(context, "dirname", &[filename])?;
    context.array_rooted(&[directory])
}
