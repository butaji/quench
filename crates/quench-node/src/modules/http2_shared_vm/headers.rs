//! Header lists as JavaScript passes and receives them (lib/internal/http2/util.js): the
//! validation `buildNgHeaderString` applies to an object or flat array, and the object
//! `toHeaderObject` folds a block into. Request and response heads live in child modules.

use super::faults::Fault;
use super::hpack::Field;
use super::{class, latin1, latin1_string, Class};
use crate::modules::js::{call_method, get, is_undefined, Context, Outcome};
use quench_runtime::{RootId, RootedError};

#[path = "headers/request_head.rs"]
mod request_head;
#[path = "headers/response_head.rs"]
mod response_head;

pub(super) use request_head::{request, RequestHead};
pub(super) use response_head::{response, response_object};

/// A flat header list holds each field as a name then a value.
pub(super) const PAIR: usize = 2;
pub(super) const STATUS: &str = ":status";
pub(super) const METHOD: &str = ":method";
pub(super) const AUTHORITY: &str = ":authority";
pub(super) const SCHEME: &str = ":scheme";
pub(super) const PATH: &str = ":path";
const PROTOCOL: &str = ":protocol";
pub(super) const DATE: &str = "date";
const HOST: &str = "host";
pub(crate) use crate::modules::keys::COOKIE;
use crate::modules::keys::SET_COOKIE;
pub(super) const METHOD_GET: &str = "GET";
pub(super) const METHOD_HEAD: &str = "HEAD";
const METHOD_CONNECT: &str = "CONNECT";
pub(crate) use crate::modules::http2_shared_vm::compat::STATUS_OK;
use crate::modules::node_errors_shared_vm::ensure;

/// The pseudo-headers RFC 9113 defines (`kValidPseudoHeaders`).
const VALID_PSEUDO_HEADERS: [&str; 6] = [STATUS, METHOD, AUTHORITY, SCHEME, PATH, PROTOCOL];

/// Fields that may carry one value only (`kSingleValueHeaders`).
const SINGLE_VALUE_HEADERS: [&str; 40] = [
    STATUS,
    METHOD,
    AUTHORITY,
    SCHEME,
    PATH,
    PROTOCOL,
    "access-control-allow-credentials",
    "access-control-max-age",
    "access-control-request-method",
    "age",
    "authorization",
    "content-encoding",
    "content-language",
    "content-length",
    "content-location",
    "content-md5",
    "content-range",
    "content-type",
    DATE,
    "dnt",
    "etag",
    "expires",
    "from",
    HOST,
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-range",
    "if-unmodified-since",
    "last-modified",
    "location",
    "max-forwards",
    "proxy-authorization",
    "range",
    "referer",
    "retry-after",
    "tk",
    "upgrade-insecure-requests",
    "user-agent",
    "x-content-type-options",
];

/// HTTP/1 connection-specific fields, which HTTP/2 forbids (RFC 9113 §8.2.2); `te` is
/// allowed only as `trailers`.
const CONNECTION_SPECIFIC: [&str; 6] = [
    "connection",
    "upgrade",
    "http2-settings",
    "keep-alive",
    "proxy-connection",
    "transfer-encoding",
];
const TE: &str = "te";
const TE_TRAILERS: &str = "trailers";

/// Which pseudo-headers a list may carry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pseudo {
    Request,
    Response,
    Trailer,
}

/// `assertValidPseudoHeader`'s set.
pub(super) fn is_valid_pseudo_header(name: &str) -> bool {
    VALID_PSEUDO_HEADERS.contains(&name)
}

fn single_value(name: &str) -> bool {
    SINGLE_VALUE_HEADERS.contains(&name)
}

fn lower(units: &[u16]) -> String {
    units
        .iter()
        .map(|&unit| {
            char::from_u32(u32::from(unit))
                .unwrap_or('\u{fffd}')
                .to_ascii_lowercase()
        })
        .collect()
}

fn text(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let units = c.to_string_code_units(value)?;
    Ok(String::from_utf16_lossy(&units))
}

/// `buildNgHeaderString(arrayOrMap, assertValuePseudoHeader)`: the fields of an object or
/// flat `[name, value, ...]` array, pseudo-headers first.
pub(super) fn fields(
    c: &mut Context<'_>,
    headers: RootId,
    rule: Pseudo,
    strict: bool,
) -> Result<Vec<Field>, RootedError> {
    let never_index = never_index_names(c, headers)?;
    let mut pseudo = Vec::new();
    let mut regular = Vec::new();
    let mut singles: Vec<String> = Vec::new();
    for (key, value) in header_pairs(c, headers)? {
        let Some(name) = field_name(c, key, value)? else {
            continue;
        };
        let single = single_value(&name);
        let values = field_values(c, value)?;
        if values.is_empty() {
            continue;
        }
        let listed = values.len() > 1;
        if strict && single {
            claim_single(c, &mut singles, &name, listed)?;
        }
        let sensitive = never_index.contains(&name);
        if name.starts_with(':') {
            pseudo.push(pseudo_field(c, rule, &name, values[0], sensitive)?);
        } else {
            regular.extend(regular_fields(
                c, &name, single, listed, &values, sensitive,
            )?);
        }
    }
    pseudo.extend(regular);
    Ok(pseudo)
}

/// The sensitive-header names of an object or list (`headers[sensitiveHeaders]`), lowercased.
fn never_index_names(c: &mut Context<'_>, headers: RootId) -> Result<Vec<String>, RootedError> {
    let sensitive_key = class(c, Class::SensitiveHeaders)?;
    let sensitive = c.get_property_rooted(headers, sensitive_key)?;
    let mut never_index = Vec::new();
    if c.truthy_rooted(sensitive)? {
        for name in c.array_like_values_rooted(sensitive)? {
            let units = c.to_string_code_units(name)?;
            never_index.push(lower(&units));
        }
    }
    Ok(never_index)
}

/// The `(name, value)` pairs of a flat list or an object's enumerable own properties.
fn header_pairs(
    c: &mut Context<'_>,
    headers: RootId,
) -> Result<Vec<(RootId, RootId)>, RootedError> {
    let mut pairs = Vec::new();
    if c.is_array_rooted(headers)? {
        let values = c.array_like_values_rooted(headers)?;
        for pair in values.chunks(PAIR) {
            let missing = c.undefined();
            pairs.push((pair[0], pair.get(1).copied().unwrap_or(missing)));
        }
    } else {
        for key in c.enumerable_own_keys_rooted(headers, false, true)? {
            let value = c.get_property_rooted(headers, key)?;
            pairs.push((key, value));
        }
    }
    Ok(pairs)
}

/// A header's lowercased name, or `None` for a field JavaScript skips: `undefined` value or
/// empty name.
fn field_name(
    c: &mut Context<'_>,
    key: RootId,
    value: RootId,
) -> Result<Option<String>, RootedError> {
    if is_undefined(c, value) {
        return Ok(None);
    }
    let units = c.to_string_code_units(key)?;
    if units.is_empty() {
        Ok(None)
    } else {
        Ok(Some(lower(&units)))
    }
}

/// The values of a field: each element of an array value, else the value itself.
fn field_values(c: &mut Context<'_>, value: RootId) -> Result<Vec<RootId>, RootedError> {
    if c.is_array_rooted(value)? {
        c.array_like_values_rooted(value)
    } else {
        Ok(vec![value])
    }
}

fn single_value_error(c: &mut Context<'_>, name: &str) -> RootedError {
    super::throw(c, Fault::HeaderSingleValue, &[name])
}

/// Records a single-value field under strict checks: a listed value, or a second occurrence
/// of the name, is refused.
fn claim_single(
    c: &mut Context<'_>,
    singles: &mut Vec<String>,
    name: &str,
    listed: bool,
) -> Result<(), RootedError> {
    if listed || singles.iter().any(|single| single.as_str() == name) {
        return Err(single_value_error(c, name));
    }
    singles.push(name.to_owned());
    Ok(())
}

/// A pseudo-header field, accepted only where the rule allows its name.
fn pseudo_field(
    c: &mut Context<'_>,
    rule: Pseudo,
    name: &str,
    value: RootId,
    sensitive: bool,
) -> Result<Field, RootedError> {
    let valid = match rule {
        Pseudo::Request => is_valid_pseudo_header(name),
        Pseudo::Response => name == STATUS,
        Pseudo::Trailer => false,
    };
    ensure(valid, || {
        super::throw(c, Fault::InvalidPseudoheader, &[name])
    })?;
    let value = latin1(c, value)?;
    Ok(Field {
        name: name.as_bytes().to_vec(),
        value,
        sensitive,
    })
}

/// The fields a regular name contributes, one per value. The single-value fields are all
/// tokens and none is connection-specific, so only the others are checked.
fn regular_fields(
    c: &mut Context<'_>,
    name: &str,
    single: bool,
    listed: bool,
    values: &[RootId],
    sensitive: bool,
) -> Result<Vec<Field>, RootedError> {
    if !single {
        validate_regular_name(c, name)?;
        check_not_connection_specific(c, name, listed, values[0])?;
    }
    let mut fields = Vec::with_capacity(values.len());
    for &value in values {
        let value = latin1(c, value)?;
        fields.push(Field {
            name: name.as_bytes().to_vec(),
            value,
            sensitive,
        });
    }
    Ok(fields)
}

fn validate_regular_name(c: &mut Context<'_>, name: &str) -> Result<(), RootedError> {
    let name_root = c.string_rooted(name);
    let label = c.undefined();
    crate::modules::http_shared_vm::outgoing::validate_header_name(c, name_root, label)?;
    Ok(())
}

/// `te` is allowed only as `trailers`; the other connection-specific fields never are.
fn check_not_connection_specific(
    c: &mut Context<'_>,
    name: &str,
    listed: bool,
    first: RootId,
) -> Result<(), RootedError> {
    let illegal = CONNECTION_SPECIFIC.contains(&name)
        || (name == TE && (listed || text(c, first)? != TE_TRAILERS));
    if illegal {
        return Err(super::throw(c, Fault::InvalidConnectionHeaders, &[name]));
    }
    Ok(())
}

/// `toHeaderObject(headers, sensitiveHeaders)` and the flat raw list it folds.
pub(super) fn received(
    c: &mut Context<'_>,
    fields: &[Field],
) -> Result<(RootId, RootId), RootedError> {
    let object = c.null_object_rooted()?;
    let mut raw = Vec::with_capacity(fields.len() * PAIR);
    let mut sensitive = Vec::new();
    for field in fields {
        let name = latin1_string(c, &field.name);
        let value = latin1_string(c, &field.value);
        raw.push(name);
        raw.push(value);
        if field.sensitive {
            sensitive.push(name);
        }
        store_received(c, object, field, name, value)?;
    }
    let sensitive = c.array_rooted(&sensitive)?;
    let key = class(c, Class::SensitiveHeaders)?;
    c.set_property_rooted(object, key, sensitive, object)?;
    let raw = c.array_rooted(&raw)?;
    Ok((object, raw))
}

/// Stores a received field on the object: a name's first value, or the join of a repeated one.
fn store_received(
    c: &mut Context<'_>,
    object: RootId,
    field: &Field,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let name_text = String::from_utf8_lossy(&field.name).into_owned();
    let value = received_value(c, &name_text, value)?;
    let existing = c.get_property_rooted(object, name)?;
    if is_undefined(c, existing) {
        let value = if name_text == SET_COOKIE {
            c.array_rooted(&[value])?
        } else {
            value
        };
        c.set_property_rooted(object, name, value, object)?;
    } else if !single_value(&name_text) {
        join_repeated(c, object, name, &name_text, existing, value)?;
    }
    Ok(())
}

/// A received `:status` is read as a number; every other value stays a string.
fn received_value(c: &mut Context<'_>, name: &str, value: RootId) -> Result<RootId, RootedError> {
    if name == STATUS {
        let number = c.to_number(value)?;
        Ok(c.number(f64::from(number as i32)))
    } else {
        Ok(value)
    }
}

/// A repeated field: `set-cookie` collects into its array, `cookie` joins with `; `, and any
/// other field joins with `, `.
fn join_repeated(
    c: &mut Context<'_>,
    object: RootId,
    name: RootId,
    name_text: &str,
    existing: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    match name_text {
        COOKIE => join_into(c, object, name, existing, value, "; "),
        SET_COOKIE => {
            call_method(c, existing, "push", &[value])?;
            Ok(())
        }
        _ => join_into(c, object, name, existing, value, ", "),
    }
}

fn join_into(
    c: &mut Context<'_>,
    object: RootId,
    name: RootId,
    existing: RootId,
    value: RootId,
    separator: &str,
) -> Result<(), RootedError> {
    let joined = format!("{}{separator}{}", text(c, existing)?, text(c, value)?);
    let joined = c.string_rooted(&joined);
    c.set_property_rooted(object, name, joined, object)?;
    Ok(())
}

/// `getAuthority(headers)`: `:authority`, else `host`.
pub(super) fn authority(c: &mut Context<'_>, headers: RootId) -> Outcome {
    let value = get(c, headers, AUTHORITY)?;
    if !is_undefined(c, value) {
        return Ok(value);
    }
    get(c, headers, HOST)
}

/// `ObjectAssign({ __proto__: null }, headers)`.
pub(super) fn null_copy(c: &mut Context<'_>, headers: RootId) -> Outcome {
    let copy = c.null_object_rooted()?;
    super::assign(c, copy, headers)?;
    Ok(copy)
}
