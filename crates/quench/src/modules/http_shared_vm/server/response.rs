//! `ServerResponse` (lib/_http_server.js): the response's construction, its assignment to a
//! socket, its `close`, and the head it writes.

use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `build_response`: the `ServerResponse` class over the outgoing message's prototype.
pub(crate) fn build_response(c: &mut Context<'_>, outgoing: RootId) -> Outcome {
    let class = constructor(c, Member::ResponseConstruct, "ServerResponse")?;
    crate::modules::stream_shared_vm::inherit(c, class, outgoing)?;
    let prototype = get(c, class, "prototype")?;
    methods(c, prototype, &[("_finish", Member::ResponseFinish)])?;
    put_number(c, prototype, "statusCode", f64::from(STATUS_OK))?;
    let undefined = c.undefined();
    put(c, prototype, "statusMessage", undefined)?;
    methods(
        c,
        prototype,
        &[
            ("assignSocket", Member::AssignSocket),
            ("detachSocket", Member::DetachSocket),
            ("writeContinue", Member::WriteContinue),
            ("writeProcessing", Member::WriteProcessing),
            ("writeEarlyHints", Member::WriteEarlyHints),
            ("_implicitHeader", Member::ImplicitHeader),
            ("writeHead", Member::WriteHead),
        ],
    )?;
    let write_head = get(c, prototype, "writeHead")?;
    put(c, prototype, "writeHeader", write_head)?;
    Ok(class)
}

/// `new ServerResponse(request, options)`: the request's method, HTTP version and `TE` settle
/// the response's framing, then the exchange is published.
pub(super) fn construct_response(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let (request, options) = (arg(c, args, 0), arg(c, args, 1));
    outgoing::initialize(c, this, options)?;
    let method = get(c, request, "method")?;
    if c.string_text(method)?.as_deref() == Some("HEAD") {
        put_bool(c, this, "_hasBody", false)?;
    }
    put(c, this, "req", request)?;
    put_bool(c, this, "sendDate", true)?;
    put_bool(c, this, "_sent100", false)?;
    put_bool(c, this, "_expect_continue", false)?;
    let major = number(c, request, "httpVersionMajor")?;
    let minor = number(c, request, "httpVersionMinor")?;
    if major < 1.0 || minor < 1.0 {
        let headers = get(c, request, "headers")?;
        let te = get(c, headers, "te")?;
        let chunked = if is_undefined(c, te) {
            false
        } else {
            has_token(&c.to_string(te)?, "chunked")
        };
        put_bool(c, this, "useChunkedEncodingByDefault", chunked)?;
        put_bool(c, this, "shouldKeepAlive", false)?;
    }
    publish_exchange(
        c,
        RESPONSE_CREATED_CHANNEL,
        &[("request", request), ("response", this)],
    )
}

/// `assignSocket(socket)`: the socket carries this response, under a `close` listener.
pub(super) fn assign_socket(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let socket = arg(c, args, 0);
    let owner = get(c, socket, "_httpMessage")?;
    if c.truthy_rooted(owner)? {
        return Err(throw_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::HTTP_SOCKET_ASSIGNED,
            "Socket already assigned",
        ));
    }
    put(c, socket, "_httpMessage", this)?;
    let listener = function(c, Member::OnResponseClose, "onServerResponseClose", &[])?;
    put_slot(c, this, Slot::CloseListener, listener)?;
    on(c, socket, "close", listener)?;
    put_slot(c, this, Slot::Socket, socket)?;
    emit(c, this, "socket", &[socket])?;
    outgoing::flush(c, this)
}

/// `detachSocket(socket)`: the socket forgets this response.
pub(super) fn detach_socket(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let socket = arg(c, args, 0);
    let listener = get_slot(c, this, Slot::CloseListener)?;
    if !is_nullish(c, listener) {
        remove_listener(c, socket, "close", listener)?;
    }
    let null = c.null();
    put(c, socket, "_httpMessage", null)?;
    put_slot(c, this, Slot::Socket, null)
}

/// `emitClose(response)`: the response's `close` fires once.
pub(super) fn emit_close(c: &mut Context<'_>, response: RootId) -> Result<(), RootedError> {
    if !truthy_member(c, response, "_closed")? {
        put_bool(c, response, "destroyed", true)?;
        put_bool(c, response, "_closed", true)?;
        emit(c, response, "close", &[])?;
    }
    Ok(())
}

/// `emitCloseNT(res)`, the response captured by its tick.
pub(super) fn emit_captured_close(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [response] = captured(c)?;
    emit_close(c, response)
}

fn write_raw(
    c: &mut Context<'_>,
    this: RootId,
    head: &str,
    callback: RootId,
) -> Result<(), RootedError> {
    let head = c.string_rooted(head);
    let ascii = c.string_rooted("ascii");
    call_method(c, this, "_writeRaw", &[head, ascii, callback]).map(drop)
}

fn write_interim(
    c: &mut Context<'_>,
    this: RootId,
    status: u16,
    callback: RootId,
) -> Result<(), RootedError> {
    write_raw(
        c,
        this,
        &format!("HTTP/1.1 {status} {}\r\n\r\n", reason(status)),
        callback,
    )
}

/// `writeContinue(callback)`: the `100` interim head, then the `_sent100` mark.
pub(super) fn write_continue(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let callback = arg(c, args, 0);
    write_interim(c, this, STATUS_CONTINUE, callback)?;
    put_bool(c, this, "_sent100", true)
}

/// `writeProcessing(callback)`: the `102` interim head.
pub(super) fn write_processing(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let callback = arg(c, args, 0);
    write_interim(c, this, STATUS_PROCESSING, callback)
}

/// `writeEarlyHints(hints, callback)`: the `103` head of the hints' `link` and other fields.
pub(super) fn write_early_hints(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let (hints, callback) = (arg(c, args, 0), arg(c, args, 1));
    if !c.is_object_rooted(hints)? || c.is_array_rooted(hints)? {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(c, hints, "hints", "Object") {
                Ok(error) | Err(error) => error,
            },
        );
    }
    match early_hints_head(c, hints)? {
        Some(head) => write_raw(c, this, &head, callback),
        None => Ok(()),
    }
}

/// The `103` head a hints object makes, or `None` when it has no `link`.
fn early_hints_head(c: &mut Context<'_>, hints: RootId) -> Result<Option<String>, RootedError> {
    let link = get(c, hints, "link")?;
    if is_nullish(c, link) {
        return Ok(None);
    }
    let link = if c.is_array_rooted(link)? {
        let separator = c.string_rooted(", ");
        let joined = call_method(c, link, "join", &[separator])?;
        c.to_string(joined)?
    } else {
        c.to_string(link)?
    };
    if link.is_empty() {
        return Ok(None);
    }
    let mut head = format!(
        "HTTP/1.1 {STATUS_EARLY_HINTS} {}\r\nLink: {link}\r\n",
        reason(STATUS_EARLY_HINTS)
    );
    for key in c.enumerable_own_keys_rooted(hints, false, true)? {
        let name = c.to_string(key)?;
        if name != "link" {
            let value = c.get_property_rooted(hints, key)?;
            let value = c.to_string(value)?;
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    head.push_str("\r\n");
    Ok(Some(head))
}

/// The position of `writeHead`'s headers argument, after the status and the reason.
const HEADERS_ARGUMENT: usize = 2;

/// `writeHead(status, reason, headers)`: the status line and headers this response stores.
pub(super) fn write_head(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (original, reason_or_headers, headers) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, HEADERS_ARGUMENT),
    );
    if truthy_member(c, this, "_header")? {
        return Err(throw_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::HTTP_HEADERS_SENT,
            "Cannot write headers after they are sent to the client",
        ));
    }
    let status = head_status(c, original)?;
    let headers = set_status_message(c, this, status, reason_or_headers, headers)?;
    put_number(c, this, "statusCode", status)?;
    let rendered = render_headers(c, this, headers)?;
    let line = status_line_for(c, this, status)?;
    settle_body_flags(c, this, status)?;
    outgoing::store_header(c, this, line, rendered)?;
    Ok(this)
}

/// `writeHead`'s status code: the number `original` is, within the status range.
fn head_status(c: &mut Context<'_>, original: RootId) -> Result<f64, RootedError> {
    let zero = c.number(0.0);
    let status = c.bitwise_or_rooted(original, zero)?;
    let status = c.to_number(status)?;
    if !STATUS_RANGE.contains(&status) {
        let message = format(c, "Invalid status code: %s", &[original])?;
        return Err(throw_coded(
            c,
            ErrorClass::RangeError,
            crate::modules::codes::HTTP_INVALID_STATUS_CODE,
            &message,
        ));
    }
    Ok(status)
}

/// `writeHead`'s reason phrase: the given one, else the status's default when none is set.
/// Returns the headers the call carries, which a missing reason moves from the second argument.
fn set_status_message(
    c: &mut Context<'_>,
    this: RootId,
    status: f64,
    reason_or_headers: RootId,
    headers: RootId,
) -> Result<RootId, RootedError> {
    if is_string(c, reason_or_headers) {
        put(c, this, "statusMessage", reason_or_headers)?;
        return Ok(headers);
    }
    let message = get(c, this, "statusMessage")?;
    if !c.truthy_rooted(message)? {
        let codes = class(c, Class::StatusCodes)?;
        let key = c.number(status);
        let default = c.get_property_rooted(codes, key)?;
        let default = if c.truthy_rooted(default)? {
            default
        } else {
            c.string_rooted("unknown")
        };
        put(c, this, "statusMessage", default)?;
    }
    if is_nullish(c, headers) {
        Ok(reason_or_headers)
    } else {
        Ok(headers)
    }
}

/// The headers a head writes: once the response has headers of its own, the given ones replace
/// them; otherwise the given ones are written as they are.
fn render_headers(
    c: &mut Context<'_>,
    this: RootId,
    headers: RootId,
) -> Result<RootId, RootedError> {
    let own = get_slot(c, this, Slot::OutHeaders)?;
    if !c.truthy_rooted(own)? {
        return Ok(headers);
    }
    if c.is_array_rooted(headers)? {
        set_header_pairs(c, this, headers)?;
    } else if c.truthy_rooted(headers)? {
        set_header_object(c, this, headers)?;
    }
    get_slot(c, this, Slot::OutHeaders)
}

/// A flat `[name, value, …]` header list: its names are removed, then the pairs appended.
fn set_header_pairs(c: &mut Context<'_>, this: RootId, headers: RootId) -> Result<(), RootedError> {
    let items = c.array_like_values_rooted(headers)?;
    if items.len() % HEADER_LINES_PER_PAIR != 0 {
        return Err(
            match crate::modules::util_shared_vm::argument_value_error(
                c,
                headers,
                "headers",
                "is invalid",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    for pair in items.chunks(HEADER_LINES_PER_PAIR) {
        call_method(c, this, "removeHeader", &[pair[0]])?;
    }
    for pair in items.chunks(HEADER_LINES_PER_PAIR) {
        if c.truthy_rooted(pair[0])? {
            call_method(c, this, "appendHeader", &[pair[0], pair[1]])?;
        }
    }
    Ok(())
}

/// A header object: each of its named values is set.
fn set_header_object(
    c: &mut Context<'_>,
    this: RootId,
    headers: RootId,
) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(headers, false, true)? {
        if c.truthy_rooted(key)? {
            let value = c.get_property_rooted(headers, key)?;
            call_method(c, this, "setHeader", &[key, value])?;
        }
    }
    Ok(())
}

/// The status line `HTTP/1.1 <status> <message>`, its message checked for header characters.
fn status_line_for(c: &mut Context<'_>, this: RootId, status: f64) -> Result<String, RootedError> {
    let message = get(c, this, "statusMessage")?;
    if outgoing::has_invalid_header_char(c, message)? {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_CHAR,
            "Invalid character in statusMessage",
        ));
    }
    let message = c.to_string(message)?;
    Ok(format!("HTTP/1.1 {status} {message}\r\n"))
}

/// The body and keep-alive flags a status and the request's `Expect` settle.
fn settle_body_flags(c: &mut Context<'_>, this: RootId, status: f64) -> Result<(), RootedError> {
    if status == f64::from(STATUS_NO_CONTENT)
        || status == f64::from(STATUS_NOT_MODIFIED)
        || INFORMATIONAL.contains(&status)
    {
        put_bool(c, this, "_hasBody", false)?;
    }
    if truthy_member(c, this, "_expect_continue")? && !truthy_member(c, this, "_sent100")? {
        put_bool(c, this, "shouldKeepAlive", false)?;
    }
    Ok(())
}

/// `implicitHeader()`: the response writes its head with its current status.
pub(super) fn implicit_header(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let status = get(c, this, "statusCode")?;
    call_method(c, this, "writeHead", &[status]).map(drop)
}
