//! `Url.prototype.resolveObject(relative)` (lib/url.js): a relative URL that is a whole URL, a
//! switch to another protocol, or a path joined onto the source path (see `resolve_path`).
use super::resolve_path::resolve_path;
use super::*;

/// `Url.prototype.resolveObject(relative)`.
pub(super) fn resolve_object(
    c: &mut Context<'_>,
    source: &Legacy,
    relative: &Legacy,
) -> Result<Legacy, RootedError> {
    let mut result = source.clone();
    let relative = relative.clone();
    result.hash.clone_from(&relative.hash);
    if relative.href.as_deref() == Some("") {
        result.set_href(c)?;
        return Ok(result);
    }
    if relative.slashes == Some(true) && !has_text(&relative.protocol) {
        return replace_with_relative(c, result, relative);
    }
    if has_text(&relative.protocol) && relative.protocol != result.protocol {
        return switch_protocol(c, result, relative);
    }
    resolve_path(c, result, relative)
}

/// A relative URL with slashes and no protocol replaces the source, keeping the source's
/// protocol.
fn replace_with_relative(
    c: &mut Context<'_>,
    source: Legacy,
    mut relative: Legacy,
) -> Result<Legacy, RootedError> {
    relative.protocol = source.protocol;
    if slashed(relative.protocol.as_deref())
        && has_text(&relative.hostname)
        && !has_text(&relative.pathname)
    {
        relative.pathname = Some("/".to_owned());
        relative.path = Some("/".to_owned());
    }
    relative.set_href(c)?;
    Ok(relative)
}

/// A relative URL with another protocol: a slashed protocol takes the relative URL's location,
/// any other only its href.
fn switch_protocol(
    c: &mut Context<'_>,
    mut result: Legacy,
    mut relative: Legacy,
) -> Result<Legacy, RootedError> {
    if !slashed(relative.protocol.as_deref()) {
        relative.set_href(c)?;
        return Ok(relative);
    }
    result.protocol.clone_from(&relative.protocol);
    adopt_switched_location(&mut result, &mut relative);
    if has_text(&result.pathname) || has_text(&result.search) {
        result.join_path();
    }
    result.slashes = merge_slashes(result.slashes, relative.slashes);
    result.set_href(c)?;
    Ok(result)
}

/// The location a switched protocol takes from the relative URL: its pathname (a hostless
/// relative URL first moves its first segment into `host`), query, host, auth, hostname and
/// port.
fn adopt_switched_location(result: &mut Legacy, relative: &mut Legacy) {
    let file = matches!(relative.protocol.as_deref(), Some("file" | "file:"));
    if !has_text(&relative.host) && !file && !is_hostless(relative.protocol.as_deref()) {
        result.pathname = Some(hostless_pathname(relative));
    } else {
        result.pathname.clone_from(&relative.pathname);
    }
    adopt_query(result, relative);
    result.host = Some(relative.host.clone().unwrap_or_default());
    result.auth.clone_from(&relative.auth);
    result.hostname = if has_text(&relative.hostname) {
        relative.hostname.clone()
    } else {
        relative.host.clone()
    };
    result.port.clone_from(&relative.port);
}

/// Segments below which a host-less pathname gets an empty leading segment, so it starts with `/`.
const MIN_ROOTED_SEGMENTS: usize = 2;

/// The pathname of a relative URL without a host: its first non-empty segment becomes `host`
/// (and `hostname`), and the path keeps the segments after it, led by an empty segment.
fn hostless_pathname(relative: &mut Legacy) -> String {
    let mut parts: Vec<String> = relative
        .pathname
        .clone()
        .unwrap_or_default()
        .split('/')
        .map(str::to_owned)
        .collect();
    relative.host = match parts.iter().position(|part| !part.is_empty()) {
        Some(index) => parts.drain(..=index).next_back(),
        None => {
            parts.clear();
            None
        }
    };
    if !has_text(&relative.host) {
        relative.host = Some(String::new());
    }
    if !has_text(&relative.hostname) {
        relative.hostname = Some(String::new());
    }
    if parts.first().map(String::as_str) != Some("") {
        parts.insert(0, String::new());
    }
    if parts.len() < MIN_ROOTED_SEGMENTS {
        parts.insert(0, String::new());
    }
    parts.join("/")
}

/// The slashes of a resolved URL: the source's `true` wins, otherwise the relative URL's.
pub(super) fn merge_slashes(source: Option<bool>, relative: Option<bool>) -> Option<bool> {
    if source == Some(true) {
        Some(true)
    } else {
        relative
    }
}

/// The query and search a relative URL carries over.
pub(super) fn adopt_query(result: &mut Legacy, relative: &Legacy) {
    result.search.clone_from(&relative.search);
    result.query.clone_from(&relative.query);
}

/// `authInHost`: `local@domain` left in the host of a non-slashed URL.
pub(super) fn split_auth_in_host(result: &mut Legacy) {
    let Some(host) = result.host.clone() else {
        return;
    };
    if host.find('@').is_some_and(|at| at > 0) {
        let mut parts = host.split('@');
        result.auth = parts.next().map(str::to_owned);
        let rest = parts.next().map(str::to_owned);
        result.host.clone_from(&rest);
        result.hostname = rest;
    }
}
