//! Applying a `RequestInit` to a request's state: the input's fields or the URL's defaults,
//! then each validated member (undici's `Request` constructor).

use super::super::{usv_or_byte_string, usv_string};
use super::*;
use crate::modules::event_target_shared_vm::Attrs;
use crate::modules::host_members::define_value;
use crate::modules::js::{is_undefined, node_state};
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{ErrorClass, plain_coded};

/// The enumerations a RequestInit member must be one of, with their defaults.
const ENUMS: [(&str, &[&str], &str); 6] = [
    (
        CACHE,
        &[
            "default",
            "no-store",
            "reload",
            "no-cache",
            "force-cache",
            "only-if-cached",
        ],
        "default",
    ),
    (
        CREDENTIALS,
        &["omit", "same-origin", "include"],
        "same-origin",
    ),
    (DUPLEX, &["half"], "half"),
    (
        MODE,
        &["same-origin", "no-cors", "cors", "navigate", "websocket"],
        "cors",
    ),
    (REDIRECT, &["follow", "manual", "error"], "follow"),
    (
        REFERRER_POLICY,
        &[
            "",
            "no-referrer",
            "no-referrer-when-downgrade",
            "same-origin",
            "origin",
            "strict-origin",
            "origin-when-cross-origin",
            "strict-origin-when-cross-origin",
            "unsafe-url",
        ],
        "",
    ),
];
const DEFAULT_REFERRER: &str = "about:client";
const DEFAULT_METHOD: &str = "GET";
/// The methods normalized to uppercase, and those Fetch forbids.
const NORMALIZED_METHODS: [&str; 6] = ["DELETE", "GET", "HEAD", "OPTIONS", "POST", "PUT"];
const FORBIDDEN_METHODS: [&str; 3] = ["CONNECT", "TRACE", "TRACK"];
const BODYLESS_METHODS: [&str; 2] = ["GET", "HEAD"];
/// The method undici warns about, and its warning.
const PATCH_LOWERCASE: &str = "patch";
const PATCH_WARNING: &str = "Using `patch` is highly likely to result in a `405 Method Not Allowed`. `PATCH` is much more likely to succeed.";
const PATCH_WARNING_CODE: &str = "UNDICI-FETCH-patch";

/// The state a request starts from, with the URL and parent signal it follows: `input`'s
/// fields when it is a Request, else `input`'s URL with the defaults.
pub(super) fn seed(
    c: &mut Context<'_>,
    input: RootId,
    input_state: Option<RootId>,
    state: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let Some(source) = input_state else {
        return default_state(c, input, state);
    };
    for name in [
        METHOD,
        REDIRECT,
        MODE,
        CREDENTIALS,
        CACHE,
        REFERRER,
        REFERRER_POLICY,
        INTEGRITY,
        KEEPALIVE,
        DUPLEX,
    ] {
        let value = get(c, source, name)?;
        put(c, state, name, value)?;
    }
    Ok((get(c, source, URL)?, get(c, source, SIGNAL)?))
}

/// The defaults of a request made from a URL string.
fn default_state(
    c: &mut Context<'_>,
    input: RootId,
    state: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let text = usv_string(c, input)?;
    let url = parse_url(c, &text)?;
    let method = c.string_rooted(DEFAULT_METHOD);
    put(c, state, METHOD, method)?;
    for (name, _, default) in ENUMS {
        let value = c.string_rooted(default);
        put(c, state, name, value)?;
    }
    let referrer = c.string_rooted(DEFAULT_REFERRER);
    put(c, state, REFERRER, referrer)?;
    let empty = c.string_rooted("");
    put(c, state, INTEGRITY, empty)?;
    let no = c.boolean(false);
    put(c, state, KEEPALIVE, no)?;
    Ok((c.string_rooted(&url), c.undefined()))
}

/// The enumeration members of `init`, each validated and stored.
pub(super) fn apply_enums(
    c: &mut Context<'_>,
    init: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    for (name, allowed, _) in ENUMS {
        if let Some(value) = enum_member(c, init, name, allowed)? {
            let value = c.string_rooted(&value);
            put(c, state, name, value)?;
        }
    }
    Ok(())
}

/// The `integrity`, `keepalive`, `referrer` and `method` members of `init`.
pub(super) fn apply_scalars(
    c: &mut Context<'_>,
    init: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let integrity = init_member(c, init, INTEGRITY)?;
    if !is_undefined(c, integrity) {
        let text = usv_string(c, integrity)?;
        let text = c.string_rooted(&text);
        put(c, state, INTEGRITY, text)?;
    }
    let keepalive = init_member(c, init, KEEPALIVE)?;
    if !is_undefined(c, keepalive) {
        let value = c.truthy_rooted(keepalive)?;
        let value = c.boolean(value);
        put(c, state, KEEPALIVE, value)?;
    }
    let referrer = init_member(c, init, REFERRER)?;
    if !is_undefined(c, referrer) {
        let text = usv_string(c, referrer)?;
        let value = if text.is_empty() {
            String::new()
        } else {
            parse_url(c, &text)?
        };
        let value = c.string_rooted(&value);
        put(c, state, REFERRER, value)?;
    }
    let method_value = init_member(c, init, METHOD)?;
    if !is_undefined(c, method_value) {
        let method = method(c, method_value)?;
        let method = c.string_rooted(&method);
        put(c, state, METHOD, method)?;
    }
    Ok(())
}

/// The signal a request owns: it follows `init.signal` when given, else the input's signal.
pub(super) fn own_signal(c: &mut Context<'_>, init: RootId, parent_signal: RootId) -> Outcome {
    let signal = init_member(c, init, SIGNAL)?;
    let parent_signal = if is_undefined(c, signal) {
        parent_signal
    } else if is_nullish(c, signal) {
        c.undefined()
    } else {
        ensure(
            !crate::modules::abort_controller_shared_vm::is_abort_signal(c, signal)?,
            || {
                type_error(
                    c,
                    "Request constructor: Expected signal (\"init.signal\") to be an instance of AbortSignal.",
                )
            },
        )?;
        signal
    };
    follow_signal(c, parent_signal)
}

/// The headers list: filled from `init.headers`, else copied from the input's list.
pub(super) fn attach_headers(
    c: &mut Context<'_>,
    state: RootId,
    init: RootId,
    input_state: Option<RootId>,
) -> Outcome {
    let (headers_object, headers_state) = headers::create(c, Guard::Request)?;
    put(c, state, HEADERS, headers_object)?;
    put(c, state, HEADERS_STATE, headers_state)?;
    let init_headers = init_member(c, init, HEADERS)?;
    if !is_undefined(c, init_headers) {
        headers::fill(c, headers_state, init_headers)?;
    } else if let Some(source) = input_state {
        let source_headers = get(c, source, HEADERS_STATE)?;
        for (name, value) in headers::raw_entries(c, source_headers)? {
            headers::append_raw(c, headers_state, &name, &value)?;
        }
    }
    Ok(headers_state)
}

/// The body: extracted from `init.body`, else the input's body piped through identity.
pub(super) fn attach_body(
    c: &mut Context<'_>,
    state: RootId,
    init: RootId,
    input_state: Option<RootId>,
    headers_state: RootId,
) -> Result<(), RootedError> {
    let init_body = init_member(c, init, BODY)?;
    let input_body = match input_state {
        Some(source) => get(c, source, BODY)?,
        None => c.null(),
    };
    let method_text = get(c, state, METHOD)?;
    let method_text = c.to_string(method_text)?;
    let has_init_body = !is_nullish(c, init_body);
    if (has_init_body || !is_nullish(c, input_body))
        && BODYLESS_METHODS.contains(&method_text.as_str())
    {
        return Err(type_error(
            c,
            "Request with GET/HEAD method cannot have body.",
        ));
    }
    let final_body = if has_init_body {
        extract_init_body(c, init, init_body, headers_state)?
    } else if !is_nullish(c, input_body) {
        if body::unusable(c, input_body)? {
            return Err(type_error(
                c,
                "Cannot construct a Request with a Request object that has already been used.",
            ));
        }
        body::pipe_through_identity(c, input_body)?
    } else {
        c.null()
    };
    put(c, state, BODY, final_body)?;
    Ok(())
}

/// The extracted `init.body`, with its content type set unless the headers already carry one.
fn extract_init_body(
    c: &mut Context<'_>,
    init: RootId,
    init_body: RootId,
    headers_state: RootId,
) -> Outcome {
    let (extracted, kind) = body::extract(c, init_body)?;
    if let Some(kind) = kind {
        if headers::get_raw(c, headers_state, "content-type")?.is_none() {
            headers::append_raw(c, headers_state, "content-type", &kind)?;
        }
    }
    if body::is_stream_init(c, init_body)? {
        let duplex = init_member(c, init, DUPLEX)?;
        if is_undefined(c, duplex) {
            return Err(type_error(
                c,
                "RequestInit: duplex option is required when sending a body.",
            ));
        }
    }
    Ok(extracted)
}

/// The enumeration `name` of `init` when it is given, or `None` when it is absent.
fn enum_member(
    c: &mut Context<'_>,
    init: RootId,
    name: &str,
    allowed: &[&str],
) -> Result<Option<String>, RootedError> {
    let value = init_member(c, init, name)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    let text = usv_string(c, value)?;
    ensure(!allowed.contains(&text.as_str()), || {
        type_error(
            c,
            &format!(
                "Request constructor: {text} is not an accepted type. Expected one of {}.",
                allowed.join(", ")
            ),
        )
    })?;
    Ok(Some(text))
}

/// The request's URL: an absolute URL without credentials.
fn parse_url(c: &mut Context<'_>, input: &str) -> Result<String, RootedError> {
    let Ok(url) = url::Url::parse(input) else {
        let cause = plain_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_URL,
            "Invalid URL",
        )?;
        let error = c.type_error_rooted(&format!("Failed to parse URL from {input}"))?;
        define_value(c, error, "cause", cause, Attrs::HIDDEN)?;
        return Err(c.throw(error));
    };
    ensure(
        !(url.username().is_empty() || url.password().is_some()),
        || {
            type_error(
                c,
                &format!(
                    "Request cannot be constructed from a URL that includes credentials: {input}"
                ),
            )
        },
    )?;
    Ok(url.into())
}

/// The method of `init`, validated and normalized.
fn method(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let method = usv_or_byte_string(c, value)?;
    if method == PATCH_LOWERCASE {
        let warning = c.string_rooted(PATCH_WARNING);
        let code = c.string_rooted(PATCH_WARNING_CODE);
        let options = literal(c, &["code"], &[code])?;
        let process = node_state(c)
            .borrow()
            .process
            .module
            .ok_or_else(|| RootedError::host("fetch has no process"))?;
        let emit = get(c, process, "emitWarning")?;
        c.call_rooted(emit, process, &[warning, options])?;
    }
    let token = !method.is_empty()
        && method
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte));
    ensure(!token, || {
        type_error(c, &format!("'{method}' is not a valid HTTP method."))
    })?;
    let upper = method.to_ascii_uppercase();
    if FORBIDDEN_METHODS.contains(&upper.as_str()) {
        return Err(type_error(
            c,
            &format!("'{method}' HTTP method is unsupported."),
        ));
    }
    Ok(if NORMALIZED_METHODS.contains(&upper.as_str()) {
        upper
    } else {
        method
    })
}
