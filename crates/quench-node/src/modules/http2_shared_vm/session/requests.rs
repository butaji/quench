//! Client requests: a request opens a stream that waits for its session to connect, then the
//! stream's head is submitted; the requests a session holds before it connects run in turn.

use super::delivery::drive_object;
use super::*;
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// `clientSession.request(headers, options)`.
pub(super) fn request(
    c: &mut Context<'_>,
    session: RootId,
    headers: RootId,
    options: RootId,
) -> Outcome {
    // A request a destroyed or closing session cannot carry fails on its stream.
    let refusal = if destroyed(c, session)? {
        Some(Fault::InvalidSession)
    } else if closed(c, session)? {
        Some(Fault::GoawaySession)
    } else {
        None
    };
    update_timer(c, session)?;
    let headers = request_headers_object(c, headers)?;
    let head = headers::request(c, headers, session)?;
    assert_is_object(c, options, "options", "Object")?;
    let options = spread(c, options)?;
    validate_priority(c, options)?;
    let end_stream = request_end_stream(c, options, head.method)?;
    let want_trailers = truthy_member(c, options, "waitForTrailers")?;
    let stream = start_request_stream(c, session, &head, options, end_stream, want_trailers)?;
    if let Some(fault) = refusal {
        refuse_request(c, stream, fault)?;
        return Ok(stream);
    }
    stream::set_pending_request(
        c,
        stream,
        PendingRequest {
            fields: head.fields,
            end_stream,
            want_trailers,
        },
    )?;
    send_on_connect(c, session, stream)?;
    Ok(stream)
}

/// The headers a request is sent with: an object or an array, never a function.
fn request_headers_object(c: &mut Context<'_>, headers: RootId) -> Result<RootId, RootedError> {
    if is_undefined(c, headers) {
        c.object_rooted()
    } else if c.is_object_rooted(headers)? && !c.is_callable_rooted(headers)? {
        Ok(headers)
    } else {
        Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                headers,
                "headers",
                &types_expectation("Object,Array"),
            )?,
        )
    }
}

/// `options.endStream`: given, or else whether the request's method carries no body.
fn request_end_stream(
    c: &mut Context<'_>,
    options: RootId,
    method: RootId,
) -> Result<bool, RootedError> {
    let end_stream = get(c, options, "endStream")?;
    if is_undefined(c, end_stream) {
        let method = c.string_text(method)?;
        Ok(matches!(
            method.as_deref(),
            Some("DELETE" | headers::METHOD_GET | headers::METHOD_HEAD)
        ))
    } else {
        validate_boolean(c, end_stream, "options.endStream")
    }
}

/// A request's stream: created for the session, given its head, its end and its trailers, and
/// watching the request's signal.
fn start_request_stream(
    c: &mut Context<'_>,
    session: RootId,
    head: &headers::RequestHead,
    options: RootId,
    end_stream: bool,
    want_trailers: bool,
) -> Result<RootId, RootedError> {
    let stream = open_request_stream(c, session)?;
    stamp_request_head(c, stream, head)?;
    if end_stream {
        call_method(c, stream, "end", &[])?;
    }
    if want_trailers {
        set_flag(c, stream, stream_flags::HAS_TRAILERS, true)?;
    }
    watch_request_signal(c, stream, options)?;
    Ok(stream)
}

/// A client stream for a request, created before the request's head is known.
fn open_request_stream(c: &mut Context<'_>, session: RootId) -> Result<RootId, RootedError> {
    let class = class(c, Class::ClientHttp2Stream)?;
    let undefined = c.undefined();
    let empty = c.object_rooted()?;
    c.construct_rooted(class, class, &[session, undefined, undefined, empty])
}

/// Record the head a request is sent with on its stream: the headers as sent, and the origin.
fn stamp_request_head(
    c: &mut Context<'_>,
    stream: RootId,
    head: &headers::RequestHead,
) -> Result<(), RootedError> {
    if let Some(object) = head.object {
        put_slot(c, stream, Slot::SentHeaders, object)?;
    }
    if let Some(raw) = head.raw {
        put_slot(c, stream, Slot::RawHeaders, raw)?;
    }
    let origin = format!(
        "{}://{}",
        c.to_string(head.scheme)?,
        c.to_string(head.authority)?
    );
    let origin = c.string_rooted(&origin);
    put_slot(c, stream, Slot::Origin, origin)?;
    Ok(())
}

/// `options.signal`: the request's stream is destroyed when the signal aborts.
fn watch_request_signal(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let signal = get(c, options, "signal")?;
    if c.truthy_rooted(signal)? {
        crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
        let aborter = closure(c, Member::RequestAborted, &[stream, signal])?;
        if truthy_member(c, signal, "aborted")? {
            let undefined = c.undefined();
            c.call_rooted(aborter, undefined, &[])?;
        } else {
            let disposable =
                crate::modules::stream_shared_vm::utils::add_abort_listener(c, signal, aborter)?;
            let dispose =
                crate::modules::stream_shared_vm::utils::registered_symbol(c, "nodejs.dispose")?;
            let dispose = c.get_property_rooted(disposable, dispose)?;
            if c.is_callable_rooted(dispose)? {
                let bound = call_method(c, dispose, "bind", &[disposable])?;
                once(c, stream, "close", bound)?;
            }
        }
    }
    Ok(())
}

/// A refused request fails its stream on the next tick.
fn refuse_request(c: &mut Context<'_>, stream: RootId, fault: Fault) -> Result<(), RootedError> {
    let error = fault.error(c, &[])?;
    let fail = closure(c, Member::RequestFailed, &[stream, error])?;
    next_tick(c, fail, &[])?;
    Ok(())
}

/// `requestOnConnect`'s queue: the request runs now when its session is connected, else once it
/// connects.
fn send_on_connect(
    c: &mut Context<'_>,
    session: RootId,
    stream: RootId,
) -> Result<(), RootedError> {
    let on_connect = closure(c, Member::RequestOnConnect, &[stream])?;
    if connecting(c, session)? {
        let pending = get_slot(c, session, Slot::PendingRequestCalls)?;
        if c.truthy_rooted(pending)? {
            call_method(c, pending, "push", &[on_connect])?;
        } else {
            let pending = c.array_rooted(&[on_connect])?;
            put_slot(c, session, Slot::PendingRequestCalls, pending)?;
            let run = closure(c, Member::RunPendingRequests, &[session])?;
            once(c, session, "connect", run)?;
        }
    } else {
        let undefined = c.undefined();
        c.call_rooted(on_connect, undefined, &[])?;
    }
    Ok(())
}

/// `setAndValidatePriorityOptions(options)`.
fn validate_priority(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    let parent = get(c, options, "parent")?;
    if is_undefined(c, parent) {
        crate::modules::stream_shared_vm::put_number(c, options, "parent", 0.0)?;
    } else {
        let number = validate_number(c, parent, "options.parent")?;
        if number < 0.0 {
            return Err(out_of_range(
                c,
                "options.parent",
                ">= 0",
                parent,
                Decoration::Shown,
            ));
        }
    }
    for name in ["exclusive", "silent"] {
        let value = get(c, options, name)?;
        if is_undefined(c, value) {
            crate::modules::stream_shared_vm::put_bool(c, options, name, false)?;
        } else {
            validate_boolean(c, value, &format!("options.{name}"))?;
        }
    }
    Ok(())
}

/// `requestOnConnect(headersList, options)`: submit a request's head once its session connects.
pub(super) fn request_on_connect(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let session = get_slot(c, stream, Slot::Session)?;
    if !c.is_object_rooted(session)? || destroyed(c, session)? {
        return Ok(());
    }
    if closed(c, session)? {
        let error = Fault::GoawaySession.error(c, &[])?;
        return call_method(c, stream, "destroy", &[error]).map(drop);
    }
    let Some(request) = stream::take_pending_request(c, stream)? else {
        return Ok(());
    };
    let submitted = with_connection(c, session, |connection| {
        connection.submit_request(&request.fields, request.end_stream, request.want_trailers)
    })?;
    match submitted {
        Some(Ok(id)) => {
            stream::init(c, stream, id)?;
            drive_object(c, session)
        }
        Some(Err(_)) => {
            let error = Fault::OutOfStreams.error(c, &[])?;
            call_method(c, stream, "destroy", &[error]).map(drop)
        }
        None => Ok(()),
    }
}

/// `runPendingRequests`: the calls the session held until it connected, then none.
pub(super) fn run_pending_requests(
    c: &mut Context<'_>,
    session: RootId,
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    let pending = get_slot(c, session, Slot::PendingRequestCalls)?;
    if c.truthy_rooted(pending)? {
        for call in c.array_like_values_rooted(pending)? {
            c.call_rooted(call, undefined, &[])?;
        }
    }
    let null = c.null();
    put_slot(c, session, Slot::PendingRequestCalls, null)?;
    Ok(())
}

/// A request's abort signal: the stream is destroyed with the signal's reason as its cause.
pub(super) fn abort_request(
    c: &mut Context<'_>,
    stream: RootId,
    signal: RootId,
) -> Result<(), RootedError> {
    let reason = get(c, signal, "reason")?;
    let error = abort_error(
        c,
        ABORTED,
        AbortLayout::NameCode,
        Some(Cause::Value(reason)),
        None,
    )?;
    call_method(c, stream, "destroy", &[error])?;
    Ok(())
}
