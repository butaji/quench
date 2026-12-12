//! Resolving CommonJS and ES module requests: the kept resolvers, explicit file paths, the entry path, and `require.resolve`'s lookup paths.

use super::*;

/// What a resolver resolves: a `require` (whose export conditions follow `--addons`), or an ES
/// module's `import`.
#[derive(Clone, Copy)]
pub(super) enum ResolveKey {
    Require { addons: bool },
    Import,
}

/// One resolver option set: the values its `ResolveKey` builds the options from.
pub(super) struct ResolveProfile {
    extensions: &'static [&'static str],
    condition_names: &'static [&'static str],
    /// Whether the module directories end with Node's global paths.
    global_paths: bool,
}

const MAIN_FILES: &[&str] = &["index"];
const REQUIRE_EXTENSIONS: &[&str] = &[".js", ".json", ".node"];

/// The option set of each resolver. `node-addons` is an export condition unless `--no-addons`.
fn resolve_profile(key: ResolveKey) -> ResolveProfile {
    match key {
        ResolveKey::Require { addons: true } => ResolveProfile {
            extensions: REQUIRE_EXTENSIONS,
            condition_names: &["node", "node-addons", "require", "default"],
            global_paths: true,
        },
        ResolveKey::Require { addons: false } => ResolveProfile {
            extensions: REQUIRE_EXTENSIONS,
            condition_names: &["node", "require", "default"],
            global_paths: true,
        },
        ResolveKey::Import => ResolveProfile {
            extensions: &[".mjs", ".js", ".json", ".cjs"],
            condition_names: &["node", "import", "default"],
            global_paths: false,
        },
    }
}

fn owned_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// The module directories of a profile: each ancestor's `node_modules`, then Node's global paths.
fn module_directories(profile: &ResolveProfile) -> Vec<String> {
    let mut modules = vec![NODE_MODULES.to_owned()];
    if profile.global_paths {
        modules.extend(
            crate::modules::module_shared_vm::global_paths()
                .iter()
                .map(|path| path.to_string_lossy().into_owned()),
        );
    }
    modules
}

/// The resolver options of `key`, derived from its option set.
pub(super) fn resolve_options(key: ResolveKey) -> oxc_resolver::ResolveOptions {
    let profile = resolve_profile(key);
    oxc_resolver::ResolveOptions {
        extensions: owned_names(profile.extensions),
        main_files: owned_names(MAIN_FILES),
        condition_names: owned_names(profile.condition_names),
        modules: module_directories(&profile),
        ..Default::default()
    }
}

thread_local! {
    /// The CommonJS resolver, kept for the thread as Node keeps `Module._pathCache` and its
    /// package config reader for the process: its cache holds each path's metadata and
    /// `package.json`, which a resolver made per require read again (undici: its
    /// `package.json` 309 times). Node enables addons by default.
    static COMMONJS_RESOLVER: oxc_resolver::Resolver =
        oxc_resolver::Resolver::new(resolve_options(ResolveKey::Require { addons: true }));
    /// The `--no-addons` CommonJS resolver, sharing the default resolver's cache.
    static NO_ADDONS_COMMONJS_RESOLVER: oxc_resolver::Resolver = COMMONJS_RESOLVER
        .with(|resolver| {
            resolver.clone_with_options(resolve_options(ResolveKey::Require { addons: false }))
        });
}

pub(crate) fn with_commonjs_resolver<R>(
    use_resolver: impl FnOnce(&oxc_resolver::Resolver) -> R,
) -> R {
    with_commonjs_resolver_for(true, use_resolver)
}

/// Runs `use_resolver` with the CommonJS resolver of the `--addons` setting.
pub(crate) fn with_commonjs_resolver_for<R>(
    addons_enabled: bool,
    use_resolver: impl FnOnce(&oxc_resolver::Resolver) -> R,
) -> R {
    if addons_enabled {
        COMMONJS_RESOLVER.with(use_resolver)
    } else {
        NO_ADDONS_COMMONJS_RESOLVER.with(use_resolver)
    }
}

thread_local! {
    /// The resolver of an ES module's imports. It shares the CommonJS resolver's cache, as
    /// Node's loaders share what they learned of the filesystem: a path either one resolved
    /// keeps its real path for the other (a symlink retargeted after a `require` still names
    /// its old target for an `import`, and the reverse).
    static IMPORT_RESOLVER: oxc_resolver::Resolver = COMMONJS_RESOLVER.with(|resolver| {
        resolver.clone_with_options(resolve_options(ResolveKey::Import))
    });
}

/// Runs `use_resolver` with the resolver of an ES module's imports.
pub(crate) fn with_import_resolver<R>(
    use_resolver: impl FnOnce(&oxc_resolver::Resolver) -> R,
) -> R {
    IMPORT_RESOLVER.with(use_resolver)
}

/// Resolves through a kept resolver. One that finds nothing resolves again through a resolver of
/// its options whose cache starts empty, so a file created since a lookup cached its absence is
/// found: Node keeps resolved requests, never failed ones. Only such a find clears the kept cache,
/// which held the stale absence; a request still missing (an optional dependency's probe) leaves
/// what the kept cache learned of every other path.
pub(crate) fn resolve_kept<T, E>(
    resolver: &oxc_resolver::Resolver,
    resolve: impl Fn(&oxc_resolver::Resolver) -> Result<T, E>,
) -> Result<T, E> {
    resolve(resolver).or_else(|_| {
        let found = resolve(&oxc_resolver::Resolver::new(resolver.options().clone()));
        if found.is_ok() {
            resolver.clear_cache();
        }
        found
    })
}

pub(crate) use crate::modules::keys::NODE_MODULES;

/// An existing explicit filesystem target needs no package or extension search.
/// URL delimiters and percent escapes stay with the full resolver.
pub(in crate::host::shared_vm) fn exact_file_path(base: &Path, specifier: &str) -> Option<PathBuf> {
    if specifier
        .chars()
        .any(|character| matches!(character, '%' | '?' | '#'))
        || !(Path::new(specifier).is_absolute()
            || specifier.starts_with("./")
            || specifier.starts_with("../"))
    {
        return None;
    }
    let path = base.join(specifier);
    path.is_file().then_some(path)
}

pub(crate) fn entry_path(path: &Path, addons_enabled: bool) -> Result<PathBuf, String> {
    let cwd = if path.is_absolute() {
        path.parent()
            .unwrap_or_else(|| Path::new("/"))
            .to_path_buf()
    } else {
        std::env::current_dir().map_err(|error| error.to_string())?
    };
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        cwd.join(path)
    };
    if let Some(path) = exact_file_path(&cwd, &path.to_string_lossy()) {
        return crate::host::real_path::real_path(&path).map_err(|error| error.to_string());
    }
    with_commonjs_resolver_for(addons_enabled, |resolver| {
        resolve_kept(resolver, |resolver| {
            resolver.resolve(&cwd, &path.to_string_lossy())
        })
    })
    .map(|resolution| resolution.full_path())
    .map_err(|error| error.to_string())
}
/// Match Node's tryGetCwd fallback for eval and stdin module setup.
pub(super) fn inline_directory(context: &mut Context<'_>) -> Result<PathBuf, RootedError> {
    let cwd = node_state(context).borrow().cwd.clone();
    if let Ok(path) = cwd.query_path() {
        return Ok(path);
    }
    crate::shared_run::current_executable()
        .map(|path| {
            path.parent()
                .unwrap_or_else(|| Path::new("/"))
                .to_path_buf()
        })
        .map_err(|error| RootedError::host(error.to_string()))
}
/// `require.resolve(request, options)`: `Module._resolveFilename(request, module, false, options)`.
pub(in crate::host::shared_vm) fn resolve(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Resolve)?;
    let parent = context.host_function_data()?;
    let lookup = lookup_paths(context, args.get(1).copied())?;
    resolve_request(context, &specifier, parent, lookup.as_deref())
}

/// `require.resolve.paths(request)`: `Module._resolveLookupPaths(request, module)`. A builtin
/// has none; a relative request resolves from its parent's directory; any other searches the
/// parent's `node_modules` chain, then the global paths.
pub(in crate::host::shared_vm) fn resolve_paths(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Resolve)?;
    if requested_builtin(context, &specifier).is_some() {
        return Ok(context.null());
    }
    let parent = context.host_function_data()?;
    let filename = get(context, parent, "filename")?;
    let filename = context.string_text(filename)?;
    let paths: Vec<String> = if is_relative_request(&specifier) {
        relative_lookup_paths(filename.as_deref())
    } else {
        parent_lookup_paths(context, parent)?
    };
    let paths = paths
        .iter()
        .map(|path| context.string_rooted(path))
        .collect::<Vec<_>>();
    context.array_rooted(&paths)
}

/// A relative request's lookup path: its parent's directory, or `.` for a parent with no file.
fn relative_lookup_paths(filename: Option<&str>) -> Vec<String> {
    let directory = filename
        .and_then(|filename| Path::new(filename).parent())
        .map_or_else(
            || ".".to_owned(),
            |directory| directory.to_string_lossy().into_owned(),
        );
    vec![directory]
}

/// A request's lookup paths when it is not relative: the parent's `paths`, then the global paths.
fn parent_lookup_paths(
    context: &mut Context<'_>,
    parent: RootId,
) -> Result<Vec<String>, RootedError> {
    let parent_paths = get(context, parent, "paths")?;
    let mut paths = Vec::new();
    if context.is_array_rooted(parent_paths)? {
        let length = get(context, parent_paths, "length")?;
        for index in 0..context.to_number(length)? as usize {
            let path = get(context, parent_paths, &index.to_string())?;
            paths.push(context.to_string(path)?);
        }
    }
    paths.extend(
        crate::modules::module_shared_vm::global_paths()
            .iter()
            .map(|path| path.to_string_lossy().into_owned()),
    );
    Ok(paths)
}

/// `_resolveLookupPaths`' relative request: a `.` followed by nothing, `.` or `/`.
pub(super) fn is_relative_request(specifier: &str) -> bool {
    let mut characters = specifier.chars();
    characters.next() == Some('.') && matches!(characters.next(), None | Some('.' | '/'))
}

/// `options.paths` of `Module._resolveFilename`, each element passed through `path.resolve`.
/// Options that are not an object, or have no `paths`, resolve from the parent.
pub(super) fn lookup_paths(
    context: &mut Context<'_>,
    options: Option<RootId>,
) -> Result<Option<Vec<PathBuf>>, RootedError> {
    let Some(options) = options else {
        return Ok(None);
    };
    if !context.is_object_rooted(options)? || context.is_callable_rooted(options)? {
        return Ok(None);
    }
    let paths = get(context, options, "paths")?;
    if context
        .rooted_value(paths)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    if !context.is_array_rooted(paths)? {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            context,
            paths,
            "options.paths",
            "is invalid",
        )?);
    }
    let path = crate::modules::path_shared_vm::module(context)?;
    let resolve = get(context, path, "resolve")?;
    let length = get(context, paths, "length")?;
    let mut directories = Vec::new();
    for index in 0..context.to_number(length)? as usize {
        let entry = get(context, paths, &index.to_string())?;
        let resolved = context.call_rooted(resolve, path, &[entry])?;
        directories.push(PathBuf::from(context.to_string(resolved)?));
    }
    Ok(Some(directories))
}

/// The argument position of `options` in `Module._resolveFilename(request, parent, isMain, options)`.
const RESOLVE_OPTIONS_ARGUMENT: usize = 3;

pub(crate) fn resolve_from_parent(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Resolve)?;
    if requested_builtin(context, &specifier).is_some() {
        return Ok(context.string_rooted(&specifier));
    }
    let parent = match args.get(1).copied() {
        Some(parent) if context.truthy_rooted(parent)? => parent,
        _ => {
            let filename = inline_directory(context)?.join("noop.js");
            module_record(context, &filename, None, false)?
        }
    };
    let lookup = lookup_paths(context, args.get(RESOLVE_OPTIONS_ARGUMENT).copied())?;
    resolve_request(context, &specifier, parent, lookup.as_deref())
}

pub(super) fn resolve_request(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
    lookup: Option<&[PathBuf]>,
) -> Result<RootId, RootedError> {
    if requested_builtin(context, specifier).is_some() {
        return Ok(context.string_rooted(specifier));
    }
    let resolution = resolve_filename_in(context, specifier, parent, lookup)?;
    let filename = record_resolution(context, specifier, resolution)?;
    Ok(context.string_rooted(&filename.to_string_lossy()))
}
