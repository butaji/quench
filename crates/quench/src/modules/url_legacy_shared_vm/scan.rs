//! The pattern scans `parse` makes over the input: the `protocolPattern`, `hostPattern` and
//! `simplePathPattern` of lib/url.js, `autoEscapeStr`, and the IPv6 host test.
use super::*;

pub(super) fn is_ipv6(hostname: &str) -> bool {
    hostname.starts_with('[') && hostname.ends_with(']')
}

/// `autoEscapeStr`.
pub(super) fn auto_escape(rest: &str) -> String {
    let mut escaped = String::with_capacity(rest.len());
    for character in rest.chars() {
        match AUTO_ESCAPES
            .iter()
            .find(|(escaped, _)| *escaped == character)
        {
            Some((_, escape)) => escaped.push_str(escape),
            None => escaped.push(character),
        }
    }
    escaped
}

/// `protocolPattern`: `/^[a-z0-9.+-]+:/i`.
pub(super) fn protocol_prefix(rest: &str) -> Option<&str> {
    let end = rest
        .bytes()
        .position(|byte| !(byte.is_ascii_alphanumeric() || b".+-".contains(&byte)))?;
    (end > 0 && rest.as_bytes()[end] == b':').then(|| &rest[..=end])
}

/// `hostPattern`: `/^\/\/[^@/]+@[^@/]+/`.
pub(super) fn has_auth_host(rest: &str) -> bool {
    let Some(tail) = rest.strip_prefix("//") else {
        return false;
    };
    let Some(at) = tail.find(['@', '/']) else {
        return false;
    };
    at > 0
        && tail.as_bytes()[at] == b'@'
        && tail[at + 1..]
            .chars()
            .next()
            .is_some_and(|next| next != '@' && next != '/')
}

/// `simplePathPattern`: `/^(\/\/?(?!\/)[^?\s]*)(\?[^\s]*)?$/`, as (pathname, search).
pub(super) fn simple_path(rest: &str) -> Option<(&str, Option<&str>)> {
    let after_slash = rest.strip_prefix('/')?;
    let start = if after_slash.starts_with('/') {
        "//".len()
    } else {
        "/".len()
    };
    if rest[start..].starts_with('/') {
        return None;
    }
    let whitespace =
        |character: char| character.is_whitespace() || character == ZERO_WIDTH_NO_BREAK_SPACE;
    let path_end = rest[start..]
        .find(|character: char| character == '?' || whitespace(character))
        .map_or(rest.len(), |end| end + start);
    let (pathname, search) = rest.split_at(path_end);
    if search.is_empty() {
        return Some((pathname, None));
    }
    (search.starts_with('?') && !search.chars().any(whitespace)).then_some((pathname, Some(search)))
}
