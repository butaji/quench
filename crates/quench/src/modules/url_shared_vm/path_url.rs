//! `url.pathToFileURL` (lib/url.js): a path, in the POSIX or Windows convention, as a file URL.
use super::*;

/// `url.pathToFileURL(path, options)`.
pub(crate) fn path_to_file_url(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = arg(c, args, 0);
    let Some(path) = c.string_text(input)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, input, "path", "string",
        )?);
    };
    let options = arg(c, args, 1);
    let windows = windows_option(c, options)?;
    let flavor = path_flavor(c, windows)?;
    let unc = windows && path.starts_with("\\\\");
    let mut resolved = resolved_path(c, flavor, input, unc, &path)?;
    if windows && resolved.starts_with("\\\\") {
        return unc_path_url(c, &resolved);
    }
    keep_trailing_separator(&path, &mut resolved, windows);
    local_path_url(c, &resolved, windows)
}

/// `path.win32` or `path.posix`, as the convention chooses.
fn path_flavor(c: &mut Context<'_>, windows: bool) -> Result<RootId, RootedError> {
    if windows {
        crate::modules::path_shared_vm::win32(c)
    } else {
        crate::modules::path_shared_vm::posix(c)
    }
}

/// The path as `path.resolve` makes it; a UNC path is kept as it is.
fn resolved_path(
    c: &mut Context<'_>,
    flavor: RootId,
    input: RootId,
    unc: bool,
    path: &str,
) -> Result<String, RootedError> {
    if unc {
        return Ok(path.to_owned());
    }
    let resolve = get(c, flavor, "resolve")?;
    let resolved = c.call_rooted(resolve, flavor, &[input])?;
    c.to_string(resolved)
}

/// `path`'s trailing separator carries over to the resolved path.
fn keep_trailing_separator(path: &str, resolved: &mut String, windows: bool) {
    let separator = if windows { '\\' } else { '/' };
    let last = path.chars().last();
    if (last == Some('/') || (windows && last == Some('\\'))) && !resolved.ends_with(separator) {
        resolved.push('/');
    }
}

/// A UNC path (`\\host\share\...`, or `\\?\UNC\...`): the binding converts its host and rest.
fn unc_path_url(c: &mut Context<'_>, resolved: &str) -> Result<RootId, RootedError> {
    const EXTENDED_UNC_PREFIX: &str = "\\\\?\\UNC\\";
    const UNC_PREFIX: &str = "\\\\";
    let prefix = if resolved.starts_with(EXTENDED_UNC_PREFIX) {
        EXTENDED_UNC_PREFIX.len()
    } else {
        UNC_PREFIX.len()
    };
    let Some(end) = resolved[prefix..].find('\\').map(|end| end + prefix) else {
        let value = c.string_rooted(resolved);
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            "path",
            "Missing UNC resource path",
        )?);
    };
    if end == UNC_PREFIX.len() {
        let value = c.string_rooted(resolved);
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            "path",
            "Empty UNC servername",
        )?);
    }
    let hostname = c.string_rooted(&resolved[prefix..end]);
    let rest = c.string_rooted(&resolved[end..]);
    let yes = c.boolean(true);
    let undefined = c.undefined();
    let binding = crate::modules::url_binding_shared_vm::binding(c)?;
    let convert = get(c, binding, "pathToFileURL")?;
    let href = c.call_rooted(convert, undefined, &[rest, yes, hostname])?;
    let href = c.to_string(href)?;
    whatwg_url(c, &href)
}

/// A local path's file URL: the binding's `pathToFileURL` on the resolved path.
fn local_path_url(
    c: &mut Context<'_>,
    resolved: &str,
    windows: bool,
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let resolved = c.string_rooted(resolved);
    let windows = c.boolean(windows);
    let binding = crate::modules::url_binding_shared_vm::binding(c)?;
    let convert = get(c, binding, "pathToFileURL")?;
    let href = c.call_rooted(convert, undefined, &[resolved, windows])?;
    let href = c.to_string(href)?;
    whatwg_url(c, &href)
}

/// The WHATWG URL object for `href`.
fn whatwg_url(c: &mut Context<'_>, href: &str) -> Result<RootId, RootedError> {
    let url = parse_url_text(c, href)?;
    crate::modules::url_whatwg_shared_vm::url_object(c, &url)
}
