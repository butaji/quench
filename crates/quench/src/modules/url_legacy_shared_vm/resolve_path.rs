//! The path half of `resolveObject` (lib/url.js): the source path and the relative path joined,
//! their dot segments resolved, and the host of a URL without slashes carried over.
use super::resolve::{adopt_query, merge_slashes, split_auth_in_host};
use super::*;

/// The flags `resolve_path` derives from both URLs, before the segments are joined.
#[derive(Clone, Copy)]
struct PathFlags {
    /// The relative URL has its own host or an absolute pathname.
    relative_absolute: bool,
    /// The result must end absolute: it starts with a slash or an empty segment.
    must_end_absolute: bool,
    /// The result started absolute (`removeAllDots`): `..` above its root is dropped.
    was_absolute: bool,
    /// The result has a protocol that takes no slashes, so its host is a path segment.
    no_leading_slashes: bool,
}

/// The flags of a path join, from the source and relative URLs.
fn path_flags(result: &Legacy, relative: &Legacy) -> PathFlags {
    let source_absolute = result
        .pathname
        .as_deref()
        .is_some_and(|path| path.starts_with('/'));
    let relative_absolute = has_text(&relative.host)
        || relative
            .pathname
            .as_deref()
            .is_some_and(|path| path.starts_with('/'));
    let was_absolute = relative_absolute
        || source_absolute
        || (has_text(&result.host) && has_text(&relative.pathname));
    PathFlags {
        relative_absolute,
        must_end_absolute: was_absolute,
        was_absolute,
        no_leading_slashes: has_text(&result.protocol) && !slashed(result.protocol.as_deref()),
    }
}

/// The path of `resolveObject`: the relative URL's location, then its segments joined onto the
/// source path.
pub(super) fn resolve_path(
    c: &mut Context<'_>,
    mut result: Legacy,
    mut relative: Legacy,
) -> Result<Legacy, RootedError> {
    let mut flags = path_flags(&result, &relative);
    let mut source_path = split_path(&result.pathname);
    let mut relative_path = split_path(&relative.pathname);
    if flags.no_leading_slashes {
        let leads = detach_hosts(
            &mut result,
            &mut relative,
            &mut source_path,
            &mut relative_path,
        );
        flags.must_end_absolute &= leads;
    }
    if flags.relative_absolute {
        adopt_relative_location(&mut result, &relative);
        source_path = relative_path;
    } else if !relative_path.is_empty() {
        source_path.pop();
        source_path.extend(relative_path);
        adopt_query(&mut result, &relative);
    } else if relative.search.is_some() {
        return adopt_search(c, result, relative, source_path, flags.no_leading_slashes);
    }
    join_segments(c, result, &relative, source_path, flags)
}

/// The segments of a pathname: none when it is absent or empty.
fn split_path(path: &Option<String>) -> Vec<String> {
    match path {
        Some(path) if !path.is_empty() => path.split('/').map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// A URL without leading slashes keeps its hosts as path segments: the source host leads the
/// source path, and a relative URL with a protocol does the same with its own host. Returns
/// whether either path now starts with an empty segment.
fn detach_hosts(
    result: &mut Legacy,
    relative: &mut Legacy,
    source_path: &mut Vec<String>,
    relative_path: &mut Vec<String>,
) -> bool {
    result.hostname = Some(String::new());
    result.port = None;
    if has_text(&result.host) {
        lead_path(result.host.take().unwrap_or_default(), source_path);
    }
    result.host = Some(String::new());
    if has_text(&relative.protocol) {
        relative.hostname = None;
        relative.port = None;
        result.auth = None;
        if has_text(&relative.host) {
            lead_path(relative.host.take().unwrap_or_default(), relative_path);
        }
        relative.host = None;
    }
    relative_path.first().map(String::as_str) == Some("")
        || source_path.first().map(String::as_str) == Some("")
}

/// `host` as the first segment of `path`: it replaces an empty leading segment, or is inserted.
fn lead_path(host: String, path: &mut Vec<String>) {
    if path.first().map(String::as_str) == Some("") {
        path[0] = host;
    } else {
        path.insert(0, host);
    }
}

/// A relative URL with its own location (a host or a hostname) takes it over from the source.
fn adopt_relative_location(result: &mut Legacy, relative: &Legacy) {
    if relative.host.is_some() {
        if result.host != relative.host {
            result.auth = None;
        }
        result.host.clone_from(&relative.host);
        result.port.clone_from(&relative.port);
    }
    if relative.hostname.is_some() {
        if result.hostname != relative.hostname {
            result.auth = None;
        }
        result.hostname.clone_from(&relative.hostname);
    }
    adopt_query(result, relative);
}

/// A relative URL that is only a search: the source keeps its path, minus its host segment when
/// it has no leading slashes.
fn adopt_search(
    c: &mut Context<'_>,
    mut result: Legacy,
    relative: Legacy,
    mut source_path: Vec<String>,
    no_leading_slashes: bool,
) -> Result<Legacy, RootedError> {
    if no_leading_slashes {
        let host = if source_path.is_empty() {
            None
        } else {
            Some(source_path.remove(0))
        };
        result.hostname.clone_from(&host);
        result.host = host;
        split_auth_in_host(&mut result);
    }
    result.search.clone_from(&relative.search);
    result.query = relative.query;
    if result.pathname.is_some() || result.search.is_some() {
        result.join_path();
    }
    result.set_href(c)?;
    Ok(result)
}

/// The joined path, after dot segments are resolved and the host is restored.
fn join_segments(
    c: &mut Context<'_>,
    mut result: Legacy,
    relative: &Legacy,
    mut source_path: Vec<String>,
    flags: PathFlags,
) -> Result<Legacy, RootedError> {
    if source_path.is_empty() {
        result.pathname = None;
        result.path = if has_text(&result.search) {
            Some(format!("/{}", result.search.as_deref().unwrap_or_default()))
        } else {
            None
        };
        result.set_href(c)?;
        return Ok(result);
    }
    let has_trailing_slash = trailing_slash(&result, relative, &source_path);
    let up = resolve_dot_segments(&mut source_path);
    close_segments(&mut source_path, up, flags, has_trailing_slash);
    let absolute = source_path
        .first()
        .is_some_and(|first| first.is_empty() || first.starts_with('/'));
    if flags.no_leading_slashes {
        detach_source_host(&mut result, &mut source_path, absolute);
    }
    root_segments(&result, &mut source_path, flags.must_end_absolute, absolute);
    store_source_path(&mut result, &source_path);
    if has_text(&relative.auth) {
        result.auth.clone_from(&relative.auth);
    }
    result.slashes = merge_slashes(result.slashes, relative.slashes);
    result.set_href(c)?;
    Ok(result)
}

/// Whether the joined path ends in a slash: after a `.` or `..` when a host or several segments
/// are involved, or when the last segment is empty.
fn trailing_slash(result: &Legacy, relative: &Legacy, source_path: &[String]) -> bool {
    let last = source_path.last().map_or("", String::as_str);
    ((has_text(&result.host) || has_text(&relative.host) || source_path.len() > 1)
        && (last == "." || last == ".."))
        || last.is_empty()
}

/// Resolves `.` and `..` segments, returning how many `..` reach above the start of the path.
fn resolve_dot_segments(path: &mut Vec<String>) -> usize {
    let mut up = 0;
    let mut index = path.len();
    while index > 0 {
        index -= 1;
        match path[index].as_str() {
            "." => {
                path.remove(index);
            }
            ".." => {
                path.remove(index);
                up += 1;
            }
            _ if up > 0 => {
                path.remove(index);
                up -= 1;
            }
            _ => {}
        }
    }
    up
}

/// Restores the `..` the dot pass kept, the leading empty segment of an absolute path, and the
/// trailing empty segment of a path that ends in a slash.
fn close_segments(path: &mut Vec<String>, up: usize, flags: PathFlags, has_trailing_slash: bool) {
    if !flags.must_end_absolute && !flags.was_absolute {
        for _ in 0..up {
            path.insert(0, "..".to_owned());
        }
    }
    if flags.must_end_absolute
        && path.first().map(String::as_str) != Some("")
        && !path.first().is_some_and(|first| first.starts_with('/'))
    {
        path.insert(0, String::new());
    }
    if has_trailing_slash && !path.join("/").ends_with('/') {
        path.push(String::new());
    }
}

/// The host of a URL without leading slashes is the path's first segment, unless the path is
/// absolute or empty; its `user@` part is split off.
fn detach_source_host(result: &mut Legacy, source_path: &mut Vec<String>, absolute: bool) {
    let host = if absolute || source_path.is_empty() {
        String::new()
    } else {
        source_path.remove(0)
    };
    result.hostname = Some(host.clone());
    result.host = Some(host);
    split_auth_in_host(result);
}

/// A path that must end absolute, or whose host leads it, starts with an empty segment.
fn root_segments(result: &Legacy, path: &mut Vec<String>, must_end_absolute: bool, absolute: bool) {
    let must_end_absolute = must_end_absolute || (has_text(&result.host) && !path.is_empty());
    if must_end_absolute && !absolute {
        path.insert(0, String::new());
    }
}

/// The pathname from the segments (none when there are none), and the path that follows it.
fn store_source_path(result: &mut Legacy, path: &[String]) {
    if path.is_empty() {
        result.pathname = None;
        result.path = None;
    } else {
        result.pathname = Some(path.join("/"));
    }
    if result.pathname.is_some() || result.search.is_some() {
        result.join_path();
    }
}
