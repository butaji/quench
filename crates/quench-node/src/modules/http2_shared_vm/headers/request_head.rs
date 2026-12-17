//! Request heads (`prepareRequestHeadersObject` and `prepareRequestHeadersArray`): the
//! headers a request is sent with, defaulted from the session, and the fields to send.

use super::*;
use crate::modules::http2_shared_vm::{get_slot, strict_single_values, throw, Slot};
use crate::modules::js::put;
use crate::modules::node_errors_shared_vm::ensure;

/// A request head: the headers as given or defaulted, the fields to send and the values
/// the stream's origin and payload default read.
pub(in crate::modules::http2_shared_vm) struct RequestHead {
    pub(in crate::modules::http2_shared_vm) object: Option<RootId>,
    pub(in crate::modules::http2_shared_vm) raw: Option<RootId>,
    pub(in crate::modules::http2_shared_vm) fields: Vec<Field>,
    pub(in crate::modules::http2_shared_vm) scheme: RootId,
    pub(in crate::modules::http2_shared_vm) authority: RootId,
    pub(in crate::modules::http2_shared_vm) method: RootId,
}

/// `prepareRequestHeadersObject` or `prepareRequestHeadersArray`, with the session's
/// authority and protocol as the defaults.
pub(in crate::modules::http2_shared_vm) fn request(
    c: &mut Context<'_>,
    headers: RootId,
    session: RootId,
) -> Result<RequestHead, RootedError> {
    let strict = strict_single_values(c, session)?;
    let session_authority = get_slot(c, session, Slot::Authority)?;
    let protocol = get_slot(c, session, Slot::Protocol)?;
    let protocol = text(c, protocol)?;
    let default_scheme = protocol.strip_suffix(':').unwrap_or(&protocol).to_owned();
    if c.is_array_rooted(headers)? {
        return request_array(c, headers, session_authority, &default_scheme, strict);
    }
    let object = null_copy(c, headers)?;
    let method = default_object_head(c, object, session_authority, &default_scheme)?;
    let fields = fields(c, object, Pseudo::Request, strict)?;
    let scheme = get(c, object, SCHEME)?;
    let authority = authority(c, object)?;
    Ok(RequestHead {
        object: Some(object),
        raw: None,
        fields,
        scheme,
        authority,
        method,
    })
}

/// The method of a request object, defaulted to GET, and the checks or defaults its
/// pseudo-headers then need: a CONNECT names only its authority.
fn default_object_head(
    c: &mut Context<'_>,
    object: RootId,
    session_authority: RootId,
    default_scheme: &str,
) -> Result<RootId, RootedError> {
    let method = get(c, object, METHOD)?;
    if is_undefined(c, method) {
        let get_method = c.string_rooted(METHOD_GET);
        put(c, object, METHOD, get_method)?;
    }
    let method = get(c, object, METHOD)?;
    let connect = c.string_text(method)?.as_deref() == Some(METHOD_CONNECT);
    let protocol_header = get(c, object, PROTOCOL)?;
    if !connect || !is_undefined(c, protocol_header) {
        default_object_pseudo(c, object, session_authority, default_scheme)?;
    } else {
        let authority = get(c, object, AUTHORITY)?;
        let scheme = get(c, object, SCHEME)?;
        let path = get(c, object, PATH)?;
        check_connect(c, authority, scheme, path)?;
    }
    Ok(method)
}

/// The authority, scheme and path a request object still lacks, from the session and the
/// default scheme.
fn default_object_pseudo(
    c: &mut Context<'_>,
    object: RootId,
    session_authority: RootId,
    default_scheme: &str,
) -> Result<(), RootedError> {
    let authority = authority(c, object)?;
    if is_undefined(c, authority) {
        put(c, object, AUTHORITY, session_authority)?;
    }
    let scheme = get(c, object, SCHEME)?;
    if is_undefined(c, scheme) {
        let scheme = c.string_rooted(default_scheme);
        put(c, object, SCHEME, scheme)?;
    }
    let path = get(c, object, PATH)?;
    if is_undefined(c, path) {
        let root = c.string_rooted("/");
        put(c, object, PATH, root)?;
    }
    Ok(())
}

/// A CONNECT request names its authority and forbids a scheme and a path.
fn check_connect(
    c: &mut Context<'_>,
    authority: RootId,
    scheme: RootId,
    path: RootId,
) -> Result<(), RootedError> {
    if is_undefined(c, authority) {
        return Err(throw(c, Fault::ConnectAuthority, &[]));
    }
    ensure(is_undefined(c, scheme), || {
        throw(c, Fault::ConnectScheme, &[])
    })?;
    ensure(is_undefined(c, path), || throw(c, Fault::ConnectPath, &[]))?;
    Ok(())
}

/// The pseudo-headers a flat request list names, each `undefined` where it names none.
struct ArrayPseudos {
    method: RootId,
    scheme: RootId,
    authority: RootId,
    path: RootId,
    protocol: RootId,
}

fn array_pseudos(c: &mut Context<'_>, values: &[RootId]) -> Result<ArrayPseudos, RootedError> {
    let undefined = c.undefined();
    let mut pseudos = ArrayPseudos {
        method: undefined,
        scheme: undefined,
        authority: undefined,
        path: undefined,
        protocol: undefined,
    };
    for pair in values.chunks(PAIR) {
        let name = c.to_string_code_units(pair[0])?;
        if name.first() != Some(&u16::from(b':')) {
            continue;
        }
        let value = pair.get(1).copied().unwrap_or(undefined);
        match lower(&name).as_str() {
            METHOD => pseudos.method = value,
            SCHEME => pseudos.scheme = value,
            AUTHORITY => pseudos.authority = value,
            PATH => pseudos.path = value,
            PROTOCOL => pseudos.protocol = value,
            _ => {}
        }
    }
    Ok(pseudos)
}

fn request_array(
    c: &mut Context<'_>,
    headers: RootId,
    session_authority: RootId,
    default_scheme: &str,
    strict: bool,
) -> Result<RequestHead, RootedError> {
    let values = c.array_like_values_rooted(headers)?;
    let mut pseudos = array_pseudos(c, &values)?;
    let mut additional = Vec::new();
    default_array_method(c, &mut pseudos, &mut additional);
    let connect = c.string_text(pseudos.method)?.as_deref() == Some(METHOD_CONNECT);
    let host = get(c, headers, HOST)?;
    if !connect || !is_undefined(c, pseudos.protocol) {
        default_array_pseudos(
            c,
            &mut pseudos,
            &mut additional,
            (host, session_authority, default_scheme),
        );
    } else {
        check_connect(c, pseudos.authority, pseudos.scheme, pseudos.path)?;
    }
    let raw = raw_request_list(c, headers, additional, values)?;
    let fields = fields(c, raw, Pseudo::Request, strict)?;
    let authority = if is_undefined(c, pseudos.authority) {
        host
    } else {
        pseudos.authority
    };
    Ok(RequestHead {
        object: None,
        raw: Some(raw),
        fields,
        scheme: pseudos.scheme,
        authority,
        method: pseudos.method,
    })
}

/// A flat request without a method is a GET; the list gains the method pseudo-header.
fn default_array_method(
    c: &mut Context<'_>,
    pseudos: &mut ArrayPseudos,
    additional: &mut Vec<RootId>,
) {
    if is_undefined(c, pseudos.method) {
        pseudos.method = c.string_rooted(METHOD_GET);
        additional.push(c.string_rooted(METHOD));
        additional.push(pseudos.method);
    }
}

/// The authority (the session's, unless a `host` field stands in), scheme and path a flat
/// non-CONNECT request still lacks, each appended to `additional` as a name and value.
fn default_array_pseudos(
    c: &mut Context<'_>,
    pseudos: &mut ArrayPseudos,
    additional: &mut Vec<RootId>,
    (host, session_authority, default_scheme): (RootId, RootId, &str),
) {
    if is_undefined(c, pseudos.authority) && is_undefined(c, host) {
        pseudos.authority = session_authority;
        additional.push(c.string_rooted(AUTHORITY));
        additional.push(pseudos.authority);
    }
    if is_undefined(c, pseudos.scheme) {
        pseudos.scheme = c.string_rooted(default_scheme);
        additional.push(c.string_rooted(SCHEME));
        additional.push(pseudos.scheme);
    }
    if is_undefined(c, pseudos.path) {
        additional.push(c.string_rooted(PATH));
        additional.push(c.string_rooted("/"));
    }
}

/// The list `fields` reads: the request's own list, or its defaulted pseudo-headers
/// followed by its values, keeping the sensitive-header names.
fn raw_request_list(
    c: &mut Context<'_>,
    headers: RootId,
    mut additional: Vec<RootId>,
    values: Vec<RootId>,
) -> Result<RootId, RootedError> {
    if additional.is_empty() {
        return Ok(headers);
    }
    additional.extend(values);
    let raw = c.array_rooted(&additional)?;
    let key = class(c, Class::SensitiveHeaders)?;
    let sensitive = c.get_property_rooted(headers, key)?;
    if !is_undefined(c, sensitive) {
        c.set_property_rooted(raw, key, sensitive, raw)?;
    }
    Ok(raw)
}
