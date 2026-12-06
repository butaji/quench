//! The authority of `Url.prototype.parse`: `user:password@host:port`, the hostname's
//! validation, and the DEP0170 warning for an invalid port.
use super::scan::is_ipv6;
use super::*;
use crate::modules::js::node_state;

/// The `auth`, `host` and `hostname` of an authority, and the text after the host.
pub(super) fn parse_authority(
    c: &mut Context<'_>,
    url: &mut Legacy,
    rest: String,
    input: &str,
) -> Result<String, RootedError> {
    let rest = take_host(c, url, rest)?;
    let (ipv6, mut rest) = split_hostname(c, url, input, rest)?;
    let mut hostname = normalize_hostname(c, url, input, ipv6)?;
    let port = url
        .port
        .clone()
        .filter(|port| !port.is_empty())
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    url.host = Some(format!("{hostname}{port}"));
    if ipv6 {
        hostname.pop();
        hostname.remove(0);
        if !rest.starts_with('/') {
            rest.insert(0, '/');
        }
    }
    url.hostname = Some(hostname);
    Ok(rest)
}

/// The `@` that ends the `auth` and the first character that ends the host, as byte indices.
fn host_bounds(rest: &str) -> (Option<usize>, Option<usize>) {
    let mut at_sign = None;
    let mut non_host = None;
    for (index, character) in rest.char_indices() {
        if NON_HOST.contains(&character) {
            non_host.get_or_insert(index);
        } else if HOST_ENDING.contains(&character) {
            non_host.get_or_insert(index);
            break;
        } else if character == '@' {
            at_sign = Some(index);
            non_host = None;
        }
    }
    (at_sign, non_host)
}

/// Sets `auth` and `host` from the authority text, then parses the host; returns the text
/// after the host.
fn take_host(c: &mut Context<'_>, url: &mut Legacy, rest: String) -> Result<String, RootedError> {
    let (at_sign, non_host) = host_bounds(&rest);
    let start = match at_sign {
        Some(at) => {
            url.auth = Some(crate::modules::url_shared_vm::decode_uri_component(
                c,
                &rest[..at],
            )?);
            at + 1
        }
        None => 0,
    };
    let (host, rest) = match non_host {
        None => (rest[start..].to_owned(), String::new()),
        Some(non_host) => (
            rest[start..non_host].to_owned(),
            rest[non_host..].to_owned(),
        ),
    };
    url.host = Some(host);
    url.parse_host();
    Ok(rest)
}

/// Splits a `/`, `\`, `#`, `?` or `:` off the hostname into `rest`; returns whether the
/// hostname is an IPv6 literal.
fn split_hostname(
    c: &mut Context<'_>,
    url: &mut Legacy,
    input: &str,
    mut rest: String,
) -> Result<(bool, String), RootedError> {
    let hostname = url.hostname.get_or_insert_with(String::new).clone();
    let ipv6 = is_ipv6(&hostname);
    if !ipv6 {
        if let Some(index) = hostname.find(['/', '\\', '#', '?', ':']) {
            if hostname.as_bytes()[index] == b':' {
                warn_invalid_port(c, input)?;
            }
            url.hostname = Some(hostname[..index].to_owned());
            rest = format!("/{}{rest}", &hostname[index..]);
        }
    }
    Ok((ipv6, rest))
}

/// The hostname as `url.hostname` keeps it: lowercased and IDNA-encoded, emptied when too long,
/// or refused when it holds a forbidden character.
fn normalize_hostname(
    c: &mut Context<'_>,
    url: &Legacy,
    input: &str,
    ipv6: bool,
) -> Result<String, RootedError> {
    let hostname = url.hostname.clone().unwrap_or_default();
    let hostname = if hostname.len() > HOSTNAME_MAX_LENGTH {
        String::new()
    } else {
        hostname.to_lowercase()
    };
    if hostname.is_empty() {
        return Ok(hostname);
    }
    if ipv6 {
        if hostname.contains(FORBIDDEN_HOST_IPV6) {
            return Err(crate::modules::url_whatwg_shared_vm::invalid_url(
                c, input, None,
            )?);
        }
        return Ok(hostname);
    }
    let hostname = idna::domain_to_ascii(&hostname).unwrap_or_default();
    if hostname.is_empty() || hostname.contains(FORBIDDEN_HOST) {
        return Err(crate::modules::url_whatwg_shared_vm::invalid_url(
            c, input, None,
        )?);
    }
    Ok(hostname)
}

/// DEP0170, once per process: `url.parse` accepted an invalid port.
fn warn_invalid_port(c: &mut Context<'_>, input: &str) -> Result<(), RootedError> {
    let primordials = crate::modules::util_shared_vm::primordials(c)?;
    let codes = get(c, primordials, "codesWarned")?;
    let key = c.string_rooted(INVALID_PORT_DEPRECATION);
    let warned = c.get_property_rooted(codes, key)?;
    if c.truthy_rooted(warned)? {
        return Ok(());
    }
    let yes = c.boolean(true);
    c.set_property_rooted(codes, key, yes, codes)?;
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let emit = get(c, process, "emitWarning")?;
    let message = c.string_rooted(&format!(
        "The URL {input} is invalid. Future versions of Node.js will throw an error."
    ));
    let kind = c.string_rooted("DeprecationWarning");
    c.call_rooted(emit, process, &[message, kind, key])?;
    Ok(())
}
