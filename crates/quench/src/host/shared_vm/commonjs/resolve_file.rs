//! Turning a require request into the filename it loads, through the host's embedded modules and the resolver.

use super::*;

pub(super) enum Request {
    Require,
    Resolve,
}

pub(super) fn specifier(
    context: &mut Context<'_>,
    args: &[RootId],
    request: Request,
) -> Result<String, RootedError> {
    let argument = args.first().copied().unwrap_or_else(|| context.undefined());
    match context.string_text(argument)? {
        Some(value) if !value.is_empty() || matches!(request, Request::Resolve) => Ok(value),
        Some(_) => {
            let error = context
                .type_error_rooted("The argument 'id' must be a non-empty string. Received ''")?;
            let code = context.string_rooted(crate::modules::codes::INVALID_ARG_VALUE.as_str());
            set(context, error, "code", code)?;
            Err(context.throw(error))
        }
        None => Err(non_string_request_error(context, argument, request)?),
    }
}

/// The `ERR_INVALID_ARG_TYPE` error of a request argument that is not a string, naming the
/// argument as `request` does (`id` for `require`, `request` for `resolve`).
fn non_string_request_error(
    context: &mut Context<'_>,
    argument: RootId,
    request: Request,
) -> Result<RootedError, RootedError> {
    let value = context
        .rooted_value(argument)
        .ok_or_else(|| RootedError::host("invalid request root"))?;
    let received = if value.is_undefined() || value.is_null() {
        context.to_string(argument)?
    } else if value.as_number().is_some() {
        format!("type number ({})", context.to_string(argument)?)
    } else if value.as_bool().is_some() {
        format!("type boolean ({})", context.to_string(argument)?)
    } else {
        "an instance of Object".to_owned()
    };
    let name = match request {
        Request::Require => "id",
        Request::Resolve => "request",
    };
    let error = context.type_error_rooted(&format!(
        "The \"{name}\" argument must be of type string. Received {received}"
    ))?;
    let code = context.string_rooted(crate::modules::codes::INVALID_ARG_TYPE.as_str());
    set(context, error, "code", code)?;
    Ok(context.throw(error))
}

/// A request's resolved file, and whether the requesting module keeps it as its resolution.
pub(super) enum Resolution {
    Found(PathBuf),
    Recorded { parent: PathBuf, target: PathBuf },
}

pub(super) fn resolve_filename(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
) -> Result<PathBuf, RootedError> {
    let resolution = resolve_filename_in(context, specifier, parent, None)?;
    record_resolution(context, specifier, resolution)
}

/// Records the resolution a parent keeps, then yields the file it names.
pub(super) fn record_resolution(
    context: &mut Context<'_>,
    specifier: &str,
    resolution: Resolution,
) -> Result<PathBuf, RootedError> {
    match resolution {
        Resolution::Found(target) => Ok(target),
        Resolution::Recorded { parent, target } => {
            node_host(context)
                .record_module_resolution(&parent, specifier, &target)
                .map_err(RootedError::host)?;
            Ok(target)
        }
    }
}

/// `Module._resolveFilename`: `lookup` holds `options.paths`, the directories a request
/// resolves from in order instead of its parent's directory. Only a request without `lookup`
/// that resolves from a parent with a filename is kept as that parent's resolution.
pub(super) fn resolve_filename_in(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
    lookup: Option<&[PathBuf]>,
) -> Result<Resolution, RootedError> {
    let filename = get(context, parent, "filename")?;
    let filename = context.string_text(filename)?;
    #[cfg(feature = "native-execution")]
    if lookup.is_none() {
        if let Some(target) = filename
            .as_deref()
            .and_then(|parent| node_host(context).embedded_resolution(Path::new(parent), specifier))
        {
            return Ok(Resolution::Found(target));
        }
    }
    let target =
        resolve_filename_from_host(context, specifier, parent, lookup, filename.as_deref())?;
    Ok(match filename {
        Some(parent) if lookup.is_none() => Resolution::Recorded {
            parent: PathBuf::from(parent),
            target,
        },
        _ => Resolution::Found(target),
    })
}

/// The directory a request resolves from: the requesting file's, else its parent's `path`.
fn request_directory(
    context: &mut Context<'_>,
    parent: RootId,
    filename: Option<&str>,
) -> Result<PathBuf, RootedError> {
    match filename {
        Some(filename) => Ok(Path::new(filename)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_owned()),
        None => {
            let directory = get(context, parent, "path")?;
            let directory = context
                .string_text(directory)?
                .ok_or_else(|| RootedError::host("invalid parent module path"))?;
            Ok(PathBuf::from(directory))
        }
    }
}

/// The embedded module a relative request names from `directory`, when the image embeds it.
#[cfg(feature = "native-execution")]
fn embedded_request_path(
    context: &mut Context<'_>,
    directory: &Path,
    specifier: &str,
) -> Option<PathBuf> {
    if !(specifier.starts_with("./") || specifier.starts_with("../")) {
        return None;
    }
    let path = directory.join(specifier).with_extension("js");
    node_host(context)
        .embedded_module(&path)
        .is_some()
        .then_some(path)
}

/// Resolves `specifier` from each base in order: an existing explicit file, else the resolver's
/// answer. The first base that is not "not found" decides, as does the last base's; a failure
/// keeps its base.
fn resolve_in_bases(
    resolver: &oxc_resolver::Resolver,
    bases: &[PathBuf],
    specifier: &str,
) -> Result<Result<oxc_resolver::Resolution, PathBuf>, (PathBuf, oxc_resolver::ResolveError)> {
    let mut failure = (
        bases
            .first()
            .map_or_else(|| PathBuf::from("."), PathBuf::clone),
        oxc_resolver::ResolveError::NotFound(specifier.to_owned()),
    );
    for directory in bases {
        if let Some(path) = exact_file_path(directory, specifier) {
            return Ok(Err(path));
        }
        match resolver.resolve(directory, specifier) {
            Ok(resolution) => return Ok(Ok(resolution)),
            Err(error @ oxc_resolver::ResolveError::NotFound(_)) => {
                failure = (directory.clone(), error)
            }
            Err(error) => return Err((directory.clone(), error)),
        }
    }
    Err(failure)
}

/// Resolves `specifier` from `bases` with the resolver, which keeps its cache. A bare specifier
/// that fails names the package file that explains the failure, if one does.
fn resolve_from_bases(
    resolver: &oxc_resolver::Resolver,
    bases: &[PathBuf],
    specifier: &str,
) -> (
    Result<Result<oxc_resolver::Resolution, PathBuf>, oxc_resolver::ResolveError>,
    Option<super::super::esm_errors::MissingPackageFile>,
) {
    match resolve_kept(resolver, |resolver| {
        resolve_in_bases(resolver, bases, specifier)
    }) {
        Ok(found) => (Ok(found), None),
        Err((base, error)) => {
            let missing_package = (matches!(error, oxc_resolver::ResolveError::NotFound(_))
                && super::super::Specifier::classify(specifier) == super::super::Specifier::Bare)
                .then(|| super::super::esm_errors::missing_package_file(resolver, &base, specifier))
                .flatten();
            (Err(error), missing_package)
        }
    }
}

/// The error of a request that does not resolve: the missing `exports` target, Node's
/// `MODULE_NOT_FOUND` with its require stack, or the loader's error for any other failure.
fn unresolved_request_error(
    context: &mut Context<'_>,
    parent: RootId,
    specifier: &str,
    error: oxc_resolver::ResolveError,
    missing_package: Option<super::super::esm_errors::MissingPackageFile>,
) -> Result<RootedError, RootedError> {
    match error {
        oxc_resolver::ResolveError::NotFound(_) => match missing_package {
            Some(super::super::esm_errors::MissingPackageFile::ExportsTarget {
                target,
                package,
            }) => missing_export_target_error(context, target, package),
            _ => require_not_found_error(context, parent, specifier),
        },
        oxc_resolver::ResolveError::Specifier(_) => {
            require_not_found_error(context, parent, specifier)
        }
        error => match super::super::esm_errors::require_unresolved(&error) {
            Some(error) => throw_module_load_error(context, error),
            None => Ok(RootedError::host(error.to_string())),
        },
    }
}

/// `finalizeEsmResolution`'s error for a missing `exports` target, with the package as `path`.
fn missing_export_target_error(
    context: &mut Context<'_>,
    target: PathBuf,
    package: PathBuf,
) -> Result<RootedError, RootedError> {
    let error = context.error_rooted(&format!("Cannot find module '{}'", target.display()))?;
    let code = context.string_rooted("MODULE_NOT_FOUND");
    set(context, error, "code", code)?;
    let path = context.string_rooted(&package.to_string_lossy());
    set(context, error, "path", path)?;
    Ok(context.throw(error))
}

/// The filenames of the modules a failed require came through, from `parent` up to the root.
fn require_stack_names(
    context: &mut Context<'_>,
    parent: RootId,
) -> Result<Vec<String>, RootedError> {
    let mut stack = Vec::new();
    let mut module = parent;
    loop {
        let name = get(context, module, "filename")?;
        if let Some(name) = context.string_text(name)? {
            stack.push(name);
        }
        module = get(context, module, "parent")?;
        if context
            .rooted_value(module)
            .is_some_and(|value| value.is_null() || value.is_undefined())
        {
            break;
        }
    }
    Ok(stack)
}

/// Node's `MODULE_NOT_FOUND` for a request no file answers, with the require stack it came from.
fn require_not_found_error(
    context: &mut Context<'_>,
    parent: RootId,
    specifier: &str,
) -> Result<RootedError, RootedError> {
    let stack = require_stack_names(context, parent)?;
    let message = format!(
        "Cannot find module '{specifier}'\nRequire stack:\n{}",
        stack
            .iter()
            .map(|name| format!("- {name}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let error = context.error_rooted(&message)?;
    let code = context.string_rooted("MODULE_NOT_FOUND");
    set(context, error, "code", code)?;
    let names = stack
        .iter()
        .map(|name| context.string_rooted(name))
        .collect::<Vec<_>>();
    let stack = context.array_rooted(&names)?;
    set(context, error, "requireStack", stack)?;
    Ok(context.throw(error))
}

/// `Module._resolveFilename`'s file for `specifier` as a require from `parent` (in `lookup`'s
/// directories when given) finds it, or the error of a request that does not resolve.
pub(super) fn resolve_filename_from_host(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
    lookup: Option<&[PathBuf]>,
    filename: Option<&str>,
) -> Result<PathBuf, RootedError> {
    let directory = request_directory(context, parent, filename)?;
    #[cfg(feature = "native-execution")]
    if let Some(path) = embedded_request_path(context, &directory, specifier) {
        return Ok(path);
    }
    let bases = lookup.map_or_else(|| vec![directory], <[PathBuf]>::to_vec);
    let addons_enabled = node_state(context).borrow().config.cli.enabled("--addons");
    let (outcome, missing_package) = with_commonjs_resolver_for(addons_enabled, |resolver| {
        resolve_from_bases(resolver, &bases, specifier)
    });
    match outcome {
        Ok(Err(exact)) => crate::host::real_path::real_path(&exact)
            .map_err(|error| RootedError::host(error.to_string())),
        Ok(Ok(resolution)) => Ok(resolution.full_path()),
        Err(error) => Err(unresolved_request_error(
            context,
            parent,
            specifier,
            error,
            missing_package,
        )?),
    }
}
