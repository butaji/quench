//! `fetch(input, init)` (undici's `lib/web/fetch/index.js`) over Node's `http` and `https`
//! clients: scheme fetches for `data:` and `blob:`, redirects, the request body written
//! from its stream, the response body as a byte stream (decoded per `content-encoding`),
//! and aborts.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::body;
use super::headers::{self, Guard};
use super::request::{self, field as rq};
use super::response::{self, BASIC, NULL_BODY_STATUSES, REDIRECT_STATUSES};

use crate::modules::host_members::{captured, current, function, members};
use crate::modules::js::{Context, Outcome, arg, call_method, get, is_nullish, is_undefined, put};
use crate::modules::webstreams_shared_vm::{
    self as web, byte, deferred, flag, literal, num, put_flag, readable, record, slots,
};
use quench_runtime::units::{HEX_DIGITS_PER_BYTE, HEXADECIMAL_RADIX};
use quench_runtime::{RootId, RootedError};

#[path = "fetch/outgoing.rs"]
mod outgoing;
#[path = "fetch/redirect.rs"]
mod redirect;
#[path = "fetch/scheme.rs"]
mod scheme;

use outgoing::{http_fetch, write_next};
use scheme::{blob_fetch, data_fetch};

members!(
    Member,
    "fetchNetwork",
    [
        OnResponse,
        OnError,
        OnAbort,
        BodyChunk,
        BodyClose,
        BodyError,
        SourceData,
        SourceEnd,
        SourceError,
        Pull,
        Cancel,
    ]
);

/// A fetch's state.
mod field {
    pub(crate) use crate::modules::keys::PROMISE;
    pub(super) const URLS: &str = "urls";
    pub(crate) use crate::modules::keys::BODY;
    pub(crate) use crate::modules::keys::HEADERS;
    pub(crate) use crate::modules::keys::METHOD;
    pub(crate) use crate::modules::keys::REDIRECT;
    pub(crate) use crate::modules::keys::SIGNAL;
    pub(super) const CLIENT: &str = "client";
    pub(crate) use crate::modules::keys::CONTROLLER;
    pub(crate) use crate::modules::keys::MESSAGE;
    pub(crate) use crate::modules::keys::SOURCE;
    pub(super) const RESPONDED: &str = "responded";
    pub(crate) use crate::modules::keys::DONE;
    pub(crate) use crate::modules::keys::LISTENER;
}
use field::*;

/// The fields of one raw header list entry: a name and a value.
const RAW_HEADER_STRIDE: usize = 2;
/// A percent-encoded byte: a `%` and the hex digits that spell it.
const PERCENT_ESCAPE_LENGTH: usize = 1 + HEX_DIGITS_PER_BYTE;

/// `TypeError('fetch failed', { cause })`.
fn network_error(c: &mut Context<'_>, cause: RootId) -> Outcome {
    let error = c.type_error_rooted("fetch failed")?;
    let key = c.string_rooted("cause");
    define_data(c, error, &[(Key::Rooted(key), cause)], Attrs::HIDDEN)?;
    Ok(error)
}

fn network_error_because(c: &mut Context<'_>, message: &str) -> Outcome {
    let cause = c.error_rooted(message)?;
    network_error(c, cause)
}

/// `fetch(input, init)`.
pub(crate) fn fetch(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let promise = deferred(c)?;
    if args.is_empty() {
        let error = super::type_error(c, "fetch: 1 argument required, but 0 found.");
        let error = web::caught(error)?;
        c.reject_promise_rooted(promise, error)?;
        return Ok(promise);
    }
    let (input, init) = (arg(c, args, 0), arg(c, args, 1));
    let request = match web::attempt(request::create(c, input, init))? {
        Ok(request) => request,
        Err(error) => {
            c.reject_promise_rooted(promise, error)?;
            return Ok(promise);
        }
    };
    let request = request::slots(c, request)?;
    let signal = get(c, request, rq::SIGNAL)?;
    if crate::modules::abort_controller_shared_vm::aborted(c, signal)? {
        let reason = get(c, signal, "reason")?;
        c.reject_promise_rooted(promise, reason)?;
        return Ok(promise);
    }
    let state = request_state(c, request, promise, signal)?;
    listen_for_abort(c, state, signal)?;
    if let Err(error) = web::attempt(start(c, state))? {
        fail(c, state, error)?;
    }
    Ok(promise)
}

/// The fetch's state record, taken from its Request.
fn request_state(
    c: &mut Context<'_>,
    request: RootId,
    promise: RootId,
    signal: RootId,
) -> Result<RootId, RootedError> {
    let url = get(c, request, rq::URL)?;
    let urls = c.array_rooted(&[url])?;
    let method = get(c, request, rq::METHOD)?;
    let redirect = get(c, request, rq::REDIRECT)?;
    let headers_state = get(c, request, rq::HEADERS_STATE)?;
    let body = get(c, request, rq::BODY)?;
    let state = record(
        c,
        &[PROMISE, URLS, METHOD, REDIRECT, HEADERS, BODY, SIGNAL],
        &[promise, urls, method, redirect, headers_state, body, signal],
    )?;
    put_flag(c, state, RESPONDED, false)?;
    put_flag(c, state, DONE, false)?;
    Ok(state)
}

/// Stops the fetch when its signal aborts, until the fetch finishes.
fn listen_for_abort(c: &mut Context<'_>, state: RootId, signal: RootId) -> Result<(), RootedError> {
    let listener = function(c, Member::OnAbort, "abort", &[state])?;
    put(c, state, LISTENER, listener)?;
    let options = literal(c, &[], &[])?;
    let once = c.boolean(true);
    put(c, options, "once", once)?;
    let kind = c.string_rooted("abort");
    call_method(c, signal, "addEventListener", &[kind, listener, options]).map(drop)
}

fn current_url(c: &mut Context<'_>, state: RootId) -> Result<String, RootedError> {
    let urls = get(c, state, URLS)?;
    let urls = c.array_like_values_rooted(urls)?;
    let last = *urls
        .last()
        .ok_or_else(|| RootedError::host("fetch has no URL"))?;
    c.to_string(last)
}

/// Rejects the fetch (once) and stops listening for its abort.
fn fail(c: &mut Context<'_>, state: RootId, error: RootId) -> Result<(), RootedError> {
    if flag(c, state, DONE)? {
        return Ok(());
    }
    finish(c, state)?;
    let promise = get(c, state, PROMISE)?;
    web::fail(c, promise, error)
}

fn finish(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    put_flag(c, state, DONE, true)?;
    let signal = get(c, state, SIGNAL)?;
    let listener = get(c, state, LISTENER)?;
    let kind = c.string_rooted("abort");
    call_method(c, signal, "removeEventListener", &[kind, listener]).map(drop)
}

/// Dispatches the fetch for the current URL's scheme.
fn start(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let url = current_url(c, state)?;
    let parsed =
        url::Url::parse(&url).map_err(|_| RootedError::host("fetch URL no longer parses"))?;
    match parsed.scheme() {
        "http" | "https" => http_fetch(c, state, &parsed),
        "data" => data_fetch(c, state, &url),
        "blob" => blob_fetch(c, state, &url),
        "about" | "file" => {
            let error = network_error_because(c, "not implemented... yet...")?;
            fail(c, state, error)
        }
        _ => {
            let error = network_error_because(c, "unknown scheme")?;
            fail(c, state, error)
        }
    }
}

fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if let Some(byte) = bytes
                .get(index + 1..index + PERCENT_ESCAPE_LENGTH)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, HEXADECIMAL_RADIX).ok())
            {
                output.push(byte);
                index += PERCENT_ESCAPE_LENGTH;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    output
}

/// The node stream a response body is read from: the message, or a zlib decoder it is
/// piped into for a `content-encoding` undici decodes.
fn decoded_source(c: &mut Context<'_>, message: RootId) -> Outcome {
    let response_headers = get(c, message, "headers")?;
    let encoding = get(c, response_headers, "content-encoding")?;
    if is_undefined(c, encoding) {
        return Ok(message);
    }
    let encoding = c.to_string(encoding)?.trim().to_ascii_lowercase();
    let factory = match encoding.as_str() {
        "gzip" | "x-gzip" => "createGunzip",
        "deflate" => "createInflate",
        "br" => "createBrotliDecompress",
        _ => return Ok(message),
    };
    let zlib = crate::host::shared_vm::commonjs::zlib_module(c)?;
    let decoder = call_method(c, zlib, factory, &[])?;
    call_method(c, message, "pipe", &[decoder])?;
    Ok(decoder)
}

fn on_response(c: &mut Context<'_>, state: RootId, message: RootId) -> Result<(), RootedError> {
    if flag(c, state, DONE)? {
        return call_method(c, message, "resume", &[]).map(drop);
    }
    let status = num(c, message, "statusCode")? as u16;
    if redirect::answer(c, state, status, message)? {
        return Ok(());
    }
    put_flag(c, state, RESPONDED, true)?;
    put(c, state, MESSAGE, message)?;
    let status_text = status_message(c, message)?;
    let body = response_body(c, state, message, status)?;
    let urls = get(c, state, URLS)?;
    let mut list = Vec::new();
    for url in c.array_like_values_rooted(urls)? {
        list.push(c.to_string(url)?);
    }
    let (object, response) = response::create(
        c,
        BASIC,
        f64::from(status),
        &status_text,
        Guard::Immutable,
        body,
        &list,
    )?;
    let headers_state = get(c, response, response::field::HEADERS_STATE)?;
    append_raw_headers(c, headers_state, message)?;
    put_flag(c, state, DONE, true)?;
    let promise = get(c, state, PROMISE)?;
    c.resolve_promise_rooted(promise, object)
}

/// The status text of a response message, empty when it has none.
fn status_message(c: &mut Context<'_>, message: RootId) -> Result<String, RootedError> {
    let status_text = get(c, message, "statusMessage")?;
    if is_nullish(c, status_text) {
        Ok(String::new())
    } else {
        c.to_string(status_text)
    }
}

/// The response's body: none for HEAD and null-body statuses (the message is drained), else
/// a byte stream of the message's decoded content.
fn response_body(c: &mut Context<'_>, state: RootId, message: RootId, status: u16) -> Outcome {
    let method = get(c, state, METHOD)?;
    let method = c.to_string(method)?;
    if method == "HEAD" || NULL_BODY_STATUSES.contains(&status) {
        call_method(c, message, "resume", &[])?;
        return Ok(c.null());
    }
    let source = decoded_source(c, message)?;
    put(c, state, SOURCE, source)?;
    let pull = function(c, Member::Pull, "", &[state])?;
    let cancel = function(c, Member::Cancel, "", &[state])?;
    let stream = byte::create_byte_readable(c, pull, cancel)?;
    let controller = get(c, stream, readable::field::CONTROLLER)?;
    put(c, state, CONTROLLER, controller)?;
    for (event, member) in [
        ("data", Member::SourceData),
        ("end", Member::SourceEnd),
        ("error", Member::SourceError),
    ] {
        let listener = function(c, member, "", &[state])?;
        let event = c.string_rooted(event);
        call_method(c, source, "on", &[event, listener])?;
    }
    call_method(c, source, "pause", &[])?;
    let object = get(c, stream, readable::field::SELF)?;
    body::from_stream(c, object)
}

/// Appends the message's raw header list (name, value, name, value...) to `headers_state`.
fn append_raw_headers(
    c: &mut Context<'_>,
    headers_state: RootId,
    message: RootId,
) -> Result<(), RootedError> {
    let raw = get(c, message, "rawHeaders")?;
    let raw = c.array_like_values_rooted(raw)?;
    for pair in raw.chunks(RAW_HEADER_STRIDE) {
        if let [name, value] = pair {
            let name = c.to_string(*name)?;
            let value = c.to_string(*value)?;
            headers::append_raw(c, headers_state, &name, &value)?;
        }
    }
    Ok(())
}

fn controller_state(c: &mut Context<'_>, state: RootId) -> Result<Option<RootId>, RootedError> {
    let controller = get(c, state, CONTROLLER)?;
    Ok((!is_undefined(c, controller)).then_some(controller))
}

pub(crate) fn member(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    let [state] = captured(c)?;
    let value = arg(c, args, 0);
    match member {
        Member::OnResponse | Member::OnError | Member::OnAbort => {
            response_member(c, member, state, value)
        }
        Member::BodyChunk | Member::BodyClose | Member::BodyError => {
            body_member(c, member, state, value)
        }
        Member::SourceData
        | Member::SourceEnd
        | Member::SourceError
        | Member::Pull
        | Member::Cancel => source_member(c, member, state, value),
    }
}

fn response_member(c: &mut Context<'_>, member: Member, state: RootId, value: RootId) -> Outcome {
    match member {
        Member::OnResponse => on_response(c, state, value)?,
        Member::OnError => on_error(c, state, value)?,
        Member::OnAbort => on_abort(c, state)?,
        Member::BodyChunk
        | Member::BodyClose
        | Member::BodyError
        | Member::SourceData
        | Member::SourceEnd
        | Member::SourceError
        | Member::Pull
        | Member::Cancel => unreachable!("only the response members route to response_member"),
    }
    Ok(c.undefined())
}

fn on_error(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    if !flag(c, state, DONE)? {
        let error = network_error(c, value)?;
        return fail(c, state, error);
    }
    if let Some(controller) = controller_state(c, state)? {
        if byte::can_close(c, controller)? {
            byte::error(c, controller, value)?;
        }
    }
    Ok(())
}

fn on_abort(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let signal = get(c, state, SIGNAL)?;
    let reason = get(c, signal, "reason")?;
    let client = get(c, state, CLIENT)?;
    if !is_undefined(c, client) {
        call_method(c, client, "destroy", &[])?;
    }
    if !flag(c, state, RESPONDED)? {
        return fail(c, state, reason);
    }
    if let Some(controller) = controller_state(c, state)? {
        if byte::can_close(c, controller)? {
            byte::error(c, controller, reason)?;
        }
    }
    let message = get(c, state, MESSAGE)?;
    call_method(c, message, "destroy", &[])?;
    Ok(())
}

fn body_member(c: &mut Context<'_>, member: Member, state: RootId, value: RootId) -> Outcome {
    let client = get(c, state, CLIENT)?;
    match member {
        Member::BodyChunk => {
            let bytes = c.view_bytes_rooted(value).unwrap_or_default();
            let chunk = crate::modules::buffer_shared_vm::from_vec(c, bytes)?;
            call_method(c, client, "write", &[chunk])?;
            write_next(c, state)?;
        }
        Member::BodyClose => {
            call_method(c, client, "end", &[])?;
        }
        Member::BodyError => {
            call_method(c, client, "destroy", &[])?;
            fail(c, state, value)?;
        }
        Member::OnResponse
        | Member::OnError
        | Member::OnAbort
        | Member::SourceData
        | Member::SourceEnd
        | Member::SourceError
        | Member::Pull
        | Member::Cancel => unreachable!("only the body members route to body_member"),
    }
    Ok(c.undefined())
}

fn source_member(c: &mut Context<'_>, member: Member, state: RootId, value: RootId) -> Outcome {
    match member {
        Member::SourceData => source_data(c, state, value)?,
        Member::SourceEnd => source_end(c, state)?,
        Member::SourceError => source_error(c, state, value)?,
        Member::Pull => {
            let source = get(c, state, SOURCE)?;
            call_method(c, source, "resume", &[])?;
            return web::resolved_undefined(c);
        }
        Member::Cancel => {
            let message = get(c, state, MESSAGE)?;
            if !is_undefined(c, message) {
                call_method(c, message, "destroy", &[])?;
            }
            finish_listening(c, state)?;
            return web::resolved_undefined(c);
        }
        Member::OnResponse
        | Member::OnError
        | Member::OnAbort
        | Member::BodyChunk
        | Member::BodyClose
        | Member::BodyError => unreachable!("only the source members route to source_member"),
    }
    Ok(c.undefined())
}

fn source_data(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    let Some(controller) = controller_state(c, state)? else {
        return Ok(());
    };
    if !byte::can_close(c, controller)? {
        return Ok(());
    }
    let bytes = c.view_bytes_rooted(value).unwrap_or_default();
    if !bytes.is_empty() {
        let chunk = c.uint8_array_from_rooted(bytes)?;
        byte::enqueue(c, controller, chunk)?;
    }
    if readable::desired_size(c, controller)?.is_some_and(|size| size <= 0.0) {
        let source = get(c, state, SOURCE)?;
        call_method(c, source, "pause", &[])?;
    }
    Ok(())
}

fn source_end(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    if let Some(controller) = controller_state(c, state)? {
        if byte::can_close(c, controller)? {
            byte::close(c, controller)?;
            let object = get(c, controller, readable::field::SELF)?;
            let request = get(c, object, "byobRequest")?;
            if !is_nullish(c, request) {
                let zero = c.number(0.0);
                call_method(c, request, "respond", &[zero])?;
            }
        }
    }
    finish_listening(c, state)
}

fn source_error(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    if let Some(controller) = controller_state(c, state)? {
        if byte::can_close(c, controller)? {
            let error = network_error(c, value)?;
            byte::error(c, controller, error)?;
        }
    }
    finish_listening(c, state)
}

/// Stops listening for the fetch's abort once its response body ended.
fn finish_listening(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let signal = get(c, state, SIGNAL)?;
    let listener = get(c, state, LISTENER)?;
    let kind = c.string_rooted("abort");
    call_method(c, signal, "removeEventListener", &[kind, listener]).map(drop)
}
