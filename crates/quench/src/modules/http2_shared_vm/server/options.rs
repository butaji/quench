//! The options an HTTP/2 server or session is constructed with: `validateSessionOptions`,
//! `initializeOptions` and `initializeTLSOptions`, with Node's defaults and bounds.

use super::*;
use crate::modules::http2_shared_vm::{
    MAX_INT, assert_is_object, faults::Fault, frame, settings::MAX_ADDITIONAL_SETTINGS, spread,
    throw, validate_boolean, validate_integer,
};
use crate::modules::js::is_nullish;
use crate::modules::stream_shared_vm::put_bool;

/// Node's default `unknownProtocolTimeout`, in milliseconds.
const DEFAULT_UNKNOWN_PROTOCOL_TIMEOUT: f64 = 10_000.0;
/// The smallest `connectionWindowSize`, and the largest flow-control window.
const MIN_CONNECTION_WINDOW_SIZE: f64 = 1.0;
const MAX_WINDOW: f64 = frame::MAX_WINDOW as f64;

/// The 32-bit option counts `initializeOptions` validates.
const UINT32_OPTIONS: [(&str, &str); 2] = [
    ("maxSessionInvalidFrames", "options.maxSessionInvalidFrames"),
    (
        "maxSessionRejectedStreams",
        "options.maxSessionRejectedStreams",
    ),
];

/// `validateSessionOptions(options)`, shared by servers and `connect`.
pub(crate) fn validate_session_options(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    let remote = get(c, options, "remoteCustomSettings")?;
    if !is_undefined(c, remote) {
        validate_custom_settings(c, options, remote)?;
    }
    let strict = get(c, options, "strictSingleValueFields")?;
    if is_undefined(c, strict) {
        put_bool(c, options, "strictSingleValueFields", true)?;
    } else {
        validate_boolean(c, strict, "options.strictSingleValueFields")?;
    }
    let window = get(c, options, "connectionWindowSize")?;
    if !is_undefined(c, window) {
        validate_integer(
            c,
            window,
            "options.connectionWindowSize",
            MIN_CONNECTION_WINDOW_SIZE,
            MAX_WINDOW,
        )?;
    }
    Ok(())
}

/// `remoteCustomSettings`: an array the session copies, of at most the additional settings
/// Node allows.
fn validate_custom_settings(
    c: &mut Context<'_>,
    options: RootId,
    remote: RootId,
) -> Result<(), RootedError> {
    if !c.is_array_rooted(remote)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            remote,
            "options.remoteCustomSettings",
            "Array",
        )?);
    }
    let copy = call_method(c, remote, "slice", &[])?;
    put(c, options, "remoteCustomSettings", copy)?;
    if c.array_like_values_rooted(copy)?.len() > MAX_ADDITIONAL_SETTINGS {
        return Err(throw(c, Fault::TooManyCustomSettings, &[]));
    }
    Ok(())
}

/// `initializeOptions(options)`.
pub(crate) fn initialize_options(c: &mut Context<'_>, given: RootId) -> Outcome {
    assert_is_object(c, given, "options", "Object")?;
    let options = spread(c, given)?;
    let settings = get(c, options, "settings")?;
    assert_is_object(c, settings, "options.settings", "Object")?;
    let settings = spread(c, settings)?;
    put(c, options, "settings", settings)?;
    validate_session_options(c, options)?;
    for (field, label) in UINT32_OPTIONS {
        let value = get(c, options, field)?;
        if !is_undefined(c, value) {
            validate_integer(c, value, label, 0.0, MAX_INT)?;
        }
    }
    default_unknown_protocol_timeout(c, options)?;
    http1_options(c, options)?;
    default_request_classes(c, options)?;
    Ok(options)
}

/// `unknownProtocolTimeout`: Node's default when unset, else a non-negative integer.
fn default_unknown_protocol_timeout(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    let timeout = get(c, options, "unknownProtocolTimeout")?;
    if is_undefined(c, timeout) {
        put_number(
            c,
            options,
            "unknownProtocolTimeout",
            DEFAULT_UNKNOWN_PROTOCOL_TIMEOUT,
        )?;
    } else {
        validate_integer(c, timeout, "options.unknownProtocolTimeout", 0.0, MAX_INT)?;
    }
    Ok(())
}

/// `http1Options`: a copy of the given ones, which the legacy `Http1*` classes fill where
/// they are unset.
fn http1_options(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    let given_http1 = get(c, options, "http1Options")?;
    let http1 = spread(c, given_http1)?;
    put(c, options, "http1Options", http1)?;
    for (legacy, name) in [
        ("Http1IncomingMessage", "IncomingMessage"),
        ("Http1ServerResponse", "ServerResponse"),
    ] {
        let value = get(c, options, legacy)?;
        let current = get(c, http1, name)?;
        if !is_undefined(c, value) && is_nullish(c, current) {
            put(c, http1, name, value)?;
        }
    }
    Ok(())
}

/// The `Http2ServerRequest` and `Http2ServerResponse` classes the options leave unset.
fn default_request_classes(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    for (name, which) in [
        ("Http2ServerRequest", Class::Http2ServerRequest),
        ("Http2ServerResponse", Class::Http2ServerResponse),
    ] {
        if !truthy_member(c, options, name)? {
            let default = class(c, which)?;
            put(c, options, name, default)?;
        }
    }
    Ok(())
}

/// `initializeTLSOptions(options, servername)`.
pub(crate) fn tls_options(c: &mut Context<'_>, given: RootId, servername: Option<&str>) -> Outcome {
    let options = initialize_options(c, given)?;
    if !truthy_member(c, options, "ALPNCallback")? {
        let mut protocols = vec![c.string_rooted(ALPN_H2)];
        let allow = get(c, options, "allowHTTP1")?;
        if c.rooted_value(allow).and_then(|value| value.as_bool()) == Some(true) {
            protocols.push(c.string_rooted(ALPN_HTTP1));
        }
        let protocols = c.array_rooted(&protocols)?;
        put(c, options, "ALPNProtocols", protocols)?;
    }
    if let Some(servername) = servername {
        if !truthy_member(c, options, "servername")? {
            let servername = c.string_rooted(servername);
            put(c, options, "servername", servername)?;
        }
    }
    Ok(options)
}
