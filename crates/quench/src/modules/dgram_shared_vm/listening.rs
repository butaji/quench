//! The receive path once listening: delivered messages, errors, and the calls queued until the socket listens.

use super::*;

pub(super) fn start_listening(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    let on_message = c.host_function_named(
        crate::host::shared_vm::operation!("dgramOnMessage"),
        "onMessage",
    )?;
    put(c, handle, "onmessage", on_message)?;
    let on_error = c.host_function_named(
        crate::host::shared_vm::operation!("dgramOnError"),
        "onError",
    )?;
    put(c, handle, "onerror", on_error)?;
    call_method(c, handle, "recvStart", &[])?;
    let yes = c.boolean(true);
    put(c, state, "receiving", yes)?;
    set_phase(c, state, BindState::Bound)?;
    for (name, receive) in [("recvBufferSize", true), ("sendBufferSize", false)] {
        let size = get(c, state, name)?;
        if c.truthy_rooted(size)? {
            buffer_size(c, socket, size, receive)?;
        }
    }
    emit(c, socket, "listening", &[])
}

fn owner(c: &mut Context<'_>, handle: RootId) -> Outcome {
    let symbol = intrinsics(c)?.owner;
    c.get_property_rooted(handle, symbol)
}

/// `onmessage(nread, handle, buf, rinfo)`.
pub(crate) fn on_message(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [nread, handle, buffer, rinfo] = args_of(c, args);
    let socket = owner(c, handle)?;
    if number_option(c, nread).is_some_and(|nread| nread < 0.0) {
        let error = errno_exception(c, nread, "recvmsg")?;
        emit(c, socket, "error", &[error])?;
        return Ok(c.undefined());
    }
    let state = state(c, socket)?;
    let address = get(c, rinfo, "address")?;
    let family = get(c, rinfo, "family")?;
    let family = c.to_string(family)?.to_lowercase();
    if blocked(c, state, BlockListOption::Receive, address, Some(family))? {
        return Ok(c.undefined());
    }
    let size = get(c, buffer, "length")?;
    put(c, rinfo, "size", size)?;
    emit(c, socket, "message", &[buffer, rinfo])?;
    Ok(c.undefined())
}

pub(crate) fn on_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [_, handle, error] = args_of(c, args);
    let socket = owner(c, handle)?;
    emit(c, socket, "error", &[error])?;
    Ok(c.undefined())
}

/// Queue `entry` until the socket is listening (`enqueue`).
pub(super) fn enqueue(
    c: &mut Context<'_>,
    socket: RootId,
    entry: RootId,
) -> Result<(), RootedError> {
    let state = state(c, socket)?;
    let queue = get(c, state, "queue")?;
    let queue = if is_undefined(c, queue) {
        create_queue(c, socket, state)?
    } else {
        queue
    };
    call_method(c, queue, "push", &[entry])?;
    Ok(())
}

/// Creates the queue of a socket that is not listening yet, and hooks its listen outcome.
fn create_queue(c: &mut Context<'_>, socket: RootId, state: RootId) -> Result<RootId, RootedError> {
    let queue = c.array_rooted(&[])?;
    put(c, state, "queue", queue)?;
    let emitter_api = node_state(c)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventEmitter configuration missing"))?;
    let emitter = get(c, emitter_api, "emitterCtor")?;
    let monitor = get(c, emitter, "errorMonitor")?;
    let success = closure(
        c,
        crate::host::shared_vm::operation!("dgramListenSuccess"),
        &[socket, monitor],
    )?;
    let failure = closure(
        c,
        crate::host::shared_vm::operation!("dgramListenError"),
        &[socket, success],
    )?;
    put(c, state, "queueFailure", failure)?;
    if c.is_symbol_rooted(monitor)? {
        call_method(c, socket, "once", &[monitor, failure])?;
    }
    let event = c.string_rooted("listening");
    call_method(c, socket, "once", &[event, success])?;
    Ok(queue)
}

pub(crate) fn listen_success(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, monitor] = captures(c)?;
    let state = state(c, socket)?;
    let failure = get(c, state, "queueFailure")?;
    if c.is_symbol_rooted(monitor)? {
        call_method(c, socket, "removeListener", &[monitor, failure])?;
    }
    let queue = get(c, state, "queue")?;
    let undefined = c.undefined();
    put(c, state, "queue", undefined)?;
    if c.is_object_rooted(queue)? {
        for entry in c.array_like_values_rooted(queue)? {
            c.call_rooted(entry, undefined, &[])?;
        }
    }
    Ok(undefined)
}

pub(crate) fn listen_error(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, success] = captures(c)?;
    let event = c.string_rooted("listening");
    call_method(c, socket, "removeListener", &[event, success])?;
    let state = state(c, socket)?;
    let undefined = c.undefined();
    put(c, state, "queue", undefined)?;
    Ok(undefined)
}
