//! The options a request is built from (`new ClientRequest(input, options, cb)`): a URL or an
//! options object, the timer and signal, the method, and the header options.

use super::timers::timer_duration;
use super::*;
use crate::modules::host_members::leading;

/// The arguments a request takes: `input`, `options` and `callback`.
const REQUEST_ARGUMENTS: usize = 3;

/// The request options from `(input, options, cb)`: a URL string or object, options, or
/// both merged.
pub(super) fn request_options(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId), RootedError> {
    let ([mut input, mut options, mut callback], _) = leading::<REQUEST_ARGUMENTS>(c, args);
    if is_string(c, input) {
        input = url_string_options(c, input)?;
    } else if crate::modules::url_shared_vm::is_url_like(c, input)? {
        let undefined = c.undefined();
        input = crate::modules::url_shared_vm::url_to_http_options(c, undefined, &[input])?;
    } else {
        callback = options;
        options = input;
        input = c.null();
    }
    if c.is_callable_rooted(options)? {
        callback = options;
        options = if is_nullish(c, input) {
            c.object_rooted()?
        } else {
            input
        };
    } else {
        options = merged_options(c, input, options)?;
    }
    Ok((options, callback))
}

/// The HTTP options of a URL string: the URL parsed, then converted to request options.
fn url_string_options(c: &mut Context<'_>, input: RootId) -> Outcome {
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("utilLazyPropertyInitialize");
    let url_class = get(c, global, "URL")?;
    let url = c.construct_rooted(url_class, url_class, &[input])?;
    let undefined = c.undefined();
    crate::modules::url_shared_vm::url_to_http_options(c, undefined, &[url])
}

/// `input` (or a fresh object) with the own properties of `options` copied onto it.
fn merged_options(c: &mut Context<'_>, input: RootId, options: RootId) -> Outcome {
    let target = if is_nullish(c, input) {
        c.object_rooted()?
    } else {
        input
    };
    if !is_nullish(c, options) {
        for key in c.enumerable_own_keys_rooted(options, true, true)? {
            let value = c.get_property_rooted(options, key)?;
            c.set_property_rooted(target, key, value, target)?;
        }
    }
    Ok(target)
}

/// `validateHost(host, name)`.
pub(super) fn validate_host(c: &mut Context<'_>, host: RootId, name: &str) -> Outcome {
    if !is_nullish(c, host) && !is_string(c, host) {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                host,
                &format!("options.{name}"),
                "of type string or one of undefined or null",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    Ok(host)
}

/// `timeout` arms the request's timer, and a `signal` aborts it and is kept off the connection.
pub(super) fn timeout_and_signal(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    connect_options: RootId,
) -> Result<(), RootedError> {
    let timeout = get(c, options, "timeout")?;
    if !is_undefined(c, timeout) {
        let duration = timer_duration(c, timeout, "timeout")?;
        let duration = c.number(duration);
        put(c, this, "timeout", duration)?;
    }
    let signal = get(c, options, "signal")?;
    if c.truthy_rooted(signal)? {
        let stream_module = crate::modules::stream_shared_vm::module(c)?;
        call_method(c, stream_module, "addAbortSignal", &[signal, this])?;
        let key = c.string_rooted("signal");
        c.delete_property_rooted(connect_options, key)?;
    }
    Ok(())
}

/// The request's method: `GET` unless given, upper-cased, and an HTTP token.
pub(super) fn request_method(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<String, RootedError> {
    let method = get(c, options, "method")?;
    let method_text = match given_method(c, method)? {
        Some(text) => checked_method(c, method, text)?,
        None => "GET".to_owned(),
    };
    let method_value = c.string_rooted(&method_text);
    put(c, this, "method", method_value)?;
    Ok(method_text)
}

/// The method text a request gives: `None` when absent or empty.
fn given_method(c: &mut Context<'_>, method: RootId) -> Result<Option<String>, RootedError> {
    if is_nullish(c, method) {
        return Ok(None);
    }
    if is_string(c, method) {
        return Ok(c.string_text(method)?.filter(|text| !text.is_empty()));
    }
    Err(
        match crate::modules::util_shared_vm::argument_type_error(
            c,
            method,
            "options.method",
            "string",
        ) {
            Ok(error) | Err(error) => error,
        },
    )
}

/// A method is an HTTP token, and is sent upper-cased.
fn checked_method(
    c: &mut Context<'_>,
    method: RootId,
    text: String,
) -> Result<String, RootedError> {
    if !text
        .chars()
        .all(crate::modules::http_protocol::is_http_token_char)
    {
        let label = c.string_rooted("Method");
        let message = format(
            c,
            "%s must be a valid HTTP token [\"%s\"]",
            &[label, method],
        )?;
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_HTTP_TOKEN,
            &message,
        ));
    }
    Ok(text.to_uppercase())
}

/// An option that is `undefined` or a boolean, validated and returned.
fn boolean_option(c: &mut Context<'_>, options: RootId, name: &str) -> Outcome {
    let value = get(c, options, name)?;
    if !is_undefined(c, value)
        && c.rooted_value(value)
            .and_then(|value| value.as_bool())
            .is_none()
    {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(
                c,
                value,
                &format!("options.{name}"),
                "boolean",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    Ok(value)
}

/// `maxHeaderSize`, `insecureHTTPParser` and `joinDuplicateHeaders`, each kept on the request.
pub(super) fn header_options(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let max_header_size = get(c, options, "maxHeaderSize")?;
    if !is_undefined(c, max_header_size) {
        let maximum = c.number(MAX_SAFE_INTEGER);
        crate::modules::util_shared_vm::validate_integer(
            c,
            max_header_size,
            "maxHeaderSize",
            0.0,
            maximum,
        )?;
    }
    put(c, this, "maxHeaderSize", max_header_size)?;
    let insecure = boolean_option(c, options, "insecureHTTPParser")?;
    put(c, this, "insecureHTTPParser", insecure)?;
    let join = boolean_option(c, options, "joinDuplicateHeaders")?;
    put(c, this, "joinDuplicateHeaders", join)
}
