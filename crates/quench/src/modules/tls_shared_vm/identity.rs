//! Certificate name authorization shared by public TLS and encrypted sockets.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, plain_coded, throw_plain_coded};
use quench_runtime::{NativeArithmetic, NativeContext, RootId, RootedError};
use std::net::IpAddr;

/// A DNS label Node accepts: non-empty printable ASCII.
fn is_ascii_label(part: &str) -> bool {
    !part.is_empty() && part.chars().all(|c| ('!'..='\u{7f}').contains(&c))
}

/// Matches a wildcard label: `prefix*suffix` against `label`, with at least three labels.
fn matches_wildcard(label: &str, subdomain: &str, labels: usize, wildcards: bool) -> bool {
    const MIN_WILDCARD_DNS_LABELS: usize = 3;
    if !wildcards || labels < MIN_WILDCARD_DNS_LABELS {
        return false;
    }
    let mut pieces = subdomain.split('*');
    let prefix = pieces.next().unwrap();
    let suffix = pieces.next().unwrap();
    if pieces.next().is_some() {
        return false;
    }
    label.len() >= prefix.len() + suffix.len()
        && label.starts_with(prefix)
        && label.ends_with(suffix)
}

fn matches_dns(host: &str, pattern: &str, wildcards: bool) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let host: Vec<_> = host.split('.').collect();
    let pattern: Vec<_> = pattern.split('.').collect();
    if host.len() != pattern.len() || !pattern.iter().all(|part| is_ascii_label(part)) {
        return false;
    }
    if host[1..] != pattern[1..] {
        return false;
    }
    let subdomain = pattern[0];
    if !subdomain.contains('*') || subdomain.contains("xn--") {
        return host[0] == subdomain;
    }
    matches_wildcard(host[0], subdomain, pattern.len(), wildcards)
}

use crate::modules::js::get;
fn format_error(context: &mut NativeContext<'_>) -> RootedError {
    throw_plain_coded(
        context,
        ErrorClass::SyntaxError,
        crate::modules::codes::TLS_CERT_ALTNAME_FORMAT,
        "Invalid subject alternative name string",
    )
}
// JSON string boundaries follow ECMA-404. Parsing uses the shared VM JSON owner.
fn quoted_end(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (index, byte) in text.bytes().enumerate().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' => escaped = true,
            b'"' => return Some(index + 1),
            _ => {}
        }
    }
    None
}
/// A JSON string at the start of `quoted`: its decoded text, and its length in bytes.
fn quoted_segment(
    context: &mut NativeContext<'_>,
    quoted: &str,
) -> Result<(String, usize), RootedError> {
    let end = quoted_end(quoted).ok_or_else(|| format_error(context))?;
    let parsed = context
        .parse_json_rooted(&quoted[..end])
        .map_err(|_| format_error(context))?;
    let text = context
        .string_text(parsed)?
        .ok_or_else(|| format_error(context))?;
    Ok((text, end))
}

/// The offset after the comma at `comma`, and the one character Node skips after it.
fn past_separator(text: &str, comma: usize) -> usize {
    let next = comma + 1;
    if next < text.len() {
        next + text[next..].chars().next().unwrap().len_utf8()
    } else {
        next
    }
}

fn alt_names(context: &mut NativeContext<'_>, text: &str) -> Result<Vec<String>, RootedError> {
    if !text.contains('"') {
        return Ok(text.split(", ").map(str::to_owned).collect());
    }
    let mut names = Vec::new();
    let mut token = String::new();
    let mut offset = 0;
    while offset < text.len() {
        let tail = &text[offset..];
        let separator = tail.find(',');
        let quote = tail.find('"');
        if let Some(quote) =
            quote.filter(|quote| separator.is_none_or(|separator| *quote < separator))
        {
            token.push_str(&tail[..quote]);
            let (segment, end) = quoted_segment(context, &tail[quote..])?;
            token.push_str(&segment);
            offset += quote + end;
        } else if let Some(separator) = separator {
            token.push_str(&tail[..separator]);
            names.push(std::mem::take(&mut token));
            offset = past_separator(text, offset + separator);
        } else {
            token.push_str(tail);
            offset = text.len();
        }
    }
    names.push(token);
    Ok(names)
}

/// The hostname as Node compares it, and its ASCII form as a root value.
fn host_names(
    context: &mut NativeContext<'_>,
    hostname: RootId,
) -> Result<(String, RootId), RootedError> {
    let empty = context.string_rooted("");
    let hostname = context.arithmetic_rooted(NativeArithmetic::Add, empty, hostname)?;
    let original = context.to_string(hostname)?;
    let ascii = url::Host::parse(&original)
        .map(|host| host.to_string())
        .unwrap_or_default();
    let hostname_root = unfqdn_root(context, hostname)?;
    let normalized = context.to_string(hostname_root)?;
    let ascii_root = context.string_rooted(&ascii);
    let ascii_root = unfqdn_root(context, ascii_root)?;
    Ok((normalized, ascii_root))
}

/// The `net` module object and its `isIP` function.
fn ip_predicate(context: &mut NativeContext<'_>) -> Result<(RootId, RootId), RootedError> {
    let api = super::facade::install(context)?;
    let net = get(context, api, "identityNet")?;
    let is_ip_fn = get(context, net, "isIP")?;
    Ok((net, is_ip_fn))
}

pub(crate) fn check_server_identity(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let hostname = args.first().copied().unwrap_or_else(|| context.undefined());
    let cert = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let subject = get(context, cert, "subject")?;
    let alt = get(context, cert, "subjectaltname")?;
    let (hostname, ascii_root) = host_names(context, hostname)?;
    let dns_array = context.array_rooted(&[])?;
    let ip_array = context.array_rooted(&[])?;
    if context.truthy_rooted(alt)? {
        collect_alt_names(context, alt, dns_array, ip_array)?;
    }
    let (net, is_ip_fn) = ip_predicate(context)?;
    let hostname_value = context.string_rooted(&hostname);
    let hostname_is_ip = context.call_rooted(is_ip_fn, net, &[hostname_value])?;
    let ascii_is_ip = context.call_rooted(is_ip_fn, net, &[ascii_root])?;
    if !context.truthy_rooted(hostname_is_ip)? && context.truthy_rooted(ascii_is_ip)? {
        return name_mismatch_error(
            context,
            &hostname,
            cert,
            "Host is a non-canonical IP address",
        );
    }
    let reason = if context.truthy_rooted(hostname_is_ip)? {
        ip_name_mismatch(context, &hostname, ip_array)?
    } else {
        dns_name_mismatch(context, &hostname, subject, alt, dns_array, ascii_root)?
    };
    match reason {
        Some(reason) => name_mismatch_error(context, &hostname, cert, &reason),
        None => Ok(context.undefined()),
    }
}

/// Adds the `subjectaltname` entries to the DNS and IP name arrays.
fn collect_alt_names(
    context: &mut NativeContext<'_>,
    alt: RootId,
    dns_array: RootId,
    ip_array: RootId,
) -> Result<(), RootedError> {
    let includes = get(context, alt, "includes")?;
    let quote = context.string_rooted("\"");
    let quoted = context.call_rooted(includes, alt, &[quote])?;
    let names = if context.truthy_rooted(quoted)? {
        let text = context.to_string(alt)?;
        let names = alt_names(context, &text)?;
        let names = names
            .iter()
            .map(|name| context.string_rooted(name))
            .collect::<Vec<_>>();
        context.array_rooted(&names)?
    } else {
        let split = get(context, alt, "split")?;
        let separator = context.string_rooted(", ");
        context.call_rooted(split, alt, &[separator])?
    };
    let for_each = get(context, names, "forEach")?;
    let data = context.array_rooted(&[dns_array, ip_array])?;
    let collect = context.host_function_with_data(
        crate::host::shared_vm::operation!("tlsCollectAltName"),
        data,
    )?;
    context.call_rooted(for_each, names, &[collect])?;
    Ok(())
}

/// The reason an IP host is not listed in the certificate, or `None` when it is.
fn ip_name_mismatch(
    context: &mut NativeContext<'_>,
    hostname: &str,
    ip_array: RootId,
) -> Result<Option<String>, RootedError> {
    let canonical = hostname
        .parse::<IpAddr>()
        .map(|ip| ip.to_string())
        .unwrap_or_default();
    let canonical = context.string_rooted(&canonical);
    let includes = get(context, ip_array, "includes")?;
    let valid = context.call_rooted(includes, ip_array, &[canonical])?;
    if context.truthy_rooted(valid)? {
        return Ok(None);
    }
    let join = get(context, ip_array, "join")?;
    let separator = context.string_rooted(", ");
    let ips = context.call_rooted(join, ip_array, &[separator])?;
    Ok(Some(format!(
        "IP: {hostname} is not in the cert's list: {}",
        context.to_string(ips)?
    )))
}

/// The reason a DNS host is not authorized by the certificate, or `None` when it is.
fn dns_name_mismatch(
    context: &mut NativeContext<'_>,
    hostname: &str,
    subject: RootId,
    alt: RootId,
    dns_array: RootId,
    ascii_root: RootId,
) -> Result<Option<String>, RootedError> {
    let length = get(context, dns_array, "length")?;
    let has_dns = context.truthy_rooted(length)?;
    let cn = if has_dns
        || context
            .rooted_value(subject)
            .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        context.undefined()
    } else {
        get(context, subject, "CN")?
    };
    if !has_dns && !context.truthy_rooted(cn)? {
        return Ok(Some("Cert does not contain a DNS name".to_owned()));
    }
    let matcher = name_matcher(context, ascii_root)?;
    if !has_dns {
        return common_name_mismatch(context, hostname, subject, matcher);
    }
    let some = get(context, dns_array, "some")?;
    let valid = context.call_rooted(some, dns_array, &[matcher])?;
    if context.truthy_rooted(valid)? {
        return Ok(None);
    }
    Ok(Some(format!(
        "Host: {hostname}. is not in the cert's altnames: {}",
        context.to_string(alt)?
    )))
}

/// The host-matching function the certificate's names are tested against: `ascii_root`'s pattern.
fn name_matcher(
    context: &mut NativeContext<'_>,
    ascii_root: RootId,
) -> Result<RootId, RootedError> {
    let host = pattern_text(context, ascii_root)?;
    let host = context.string_rooted(&host);
    let data = context.array_rooted(&[host])?;
    context.host_function_with_data(crate::host::shared_vm::operation!("tlsMatchName"), data)
}

/// The reason the subject common name does not match the host, or `None` when it does.
fn common_name_mismatch(
    context: &mut NativeContext<'_>,
    hostname: &str,
    subject: RootId,
    matcher: RootId,
) -> Result<Option<String>, RootedError> {
    let cn = get(context, subject, "CN")?;
    let valid = if context.is_array_rooted(cn)? {
        let some = get(context, cn, "some")?;
        context.call_rooted(some, cn, &[matcher])?
    } else if context.truthy_rooted(cn)? {
        let undefined = context.undefined();
        context.call_rooted(matcher, undefined, &[cn])?
    } else {
        context.boolean(false)
    };
    if context.truthy_rooted(valid)? {
        return Ok(None);
    }
    Ok(Some(format!(
        "Host: {hostname}. is not cert's CN: {}",
        context.to_string(cn)?
    )))
}

/// The `ERR_TLS_CERT_ALTNAME_INVALID` error for `hostname`, carrying the reason and certificate.
fn name_mismatch_error(
    context: &mut NativeContext<'_>,
    hostname: &str,
    cert: RootId,
    reason: &str,
) -> Result<RootId, RootedError> {
    let error = plain_coded(
        context,
        ErrorClass::Error,
        crate::modules::codes::TLS_CERT_ALTNAME_INVALID,
        &format!("Hostname/IP does not match certificate's altnames: {reason}"),
    )?;
    let reason = context.string_rooted(reason);
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("reason"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[reason],
    )?;
    let host = context.string_rooted(hostname);
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("host"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[host],
    )?;
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("cert"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[cert],
    )?;
    Ok(error)
}

pub(crate) fn collect_alt_name(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let name = args.first().copied().unwrap_or_else(|| context.undefined());
    let data = context.host_function_data()?;
    for (prefix, offset, owner) in [
        ("DNS:", "DNS:".len(), "0"),
        ("IP Address:", "IP Address:".len(), "1"),
    ] {
        let starts_with = get(context, name, "startsWith")?;
        let prefix = context.string_rooted(prefix);
        let matched = context.call_rooted(starts_with, name, &[prefix])?;
        if !context.truthy_rooted(matched)? {
            continue;
        }
        let slice = get(context, name, "slice")?;
        let offset = context.number(offset as f64);
        let mut value = context.call_rooted(slice, name, &[offset])?;
        if owner == "1" {
            let text = context.to_string(value)?;
            let canonical = text
                .parse::<IpAddr>()
                .map(|ip| ip.to_string())
                .unwrap_or_default();
            value = context.string_rooted(&canonical);
        }
        let array = get(context, data, owner)?;
        let push = get(context, array, "push")?;
        context.call_rooted(push, array, &[value])?;
        break;
    }
    Ok(context.undefined())
}

pub(crate) fn match_name(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let pattern = args.first().copied().unwrap_or_else(|| context.undefined());
    if !context.truthy_rooted(pattern)? {
        return Ok(context.boolean(false));
    }
    let data = context.host_function_data()?;
    let host = get(context, data, "0")?;
    let host = context.to_string(host)?;
    let pattern = pattern_text(context, pattern)?;
    Ok(context.boolean(matches_dns(&host, &pattern, true)))
}

/// `unfqdn(host)`: the name without its trailing root label.
fn unfqdn(name: &str) -> &str {
    name.strip_suffix('.').unwrap_or(name)
}

fn unfqdn_root(context: &mut NativeContext<'_>, value: RootId) -> Result<RootId, RootedError> {
    let text = context.to_string(value)?;
    Ok(context.string_rooted(unfqdn(&text)))
}

/// A name as `check` compares it: without its root label, ASCII letters lowercased.
fn pattern_text(context: &mut NativeContext<'_>, value: RootId) -> Result<String, RootedError> {
    let text = context.to_string(value)?;
    Ok(unfqdn(&text).to_ascii_lowercase())
}
