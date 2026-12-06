//! `connect` and `disconnect`: the peer resolved, connected and announced.

use super::*;

pub(crate) fn connect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let [port, mut address, mut callback] = args_of(c, args);
    let port = validate_port(c, port, false)?;
    if c.is_callable_rooted(address)? {
        callback = address;
        address = c.string_rooted("");
    } else if is_undefined(c, address) {
        address = c.string_rooted("");
    }
    if c.string_text(address)?.is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, address, "address", "string",
        )?);
    }
    let state = state(c, this)?;
    if phase::<ConnectState>(c, state)? != ConnectState::Disconnected {
        return Err(crate::modules::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::SOCKET_DGRAM_IS_CONNECTED,
            "Already connected",
        ));
    }
    set_phase(c, state, ConnectState::Connecting)?;
    bind_implicitly(c, this, state)?;
    let pending = closure(
        c,
        crate::host::shared_vm::operation!("dgramConnectNow"),
        &[this, port, address, callback],
    )?;
    if phase::<BindState>(c, state)? != BindState::Bound {
        enqueue(c, this, pending)?;
    } else {
        let undefined = c.undefined();
        c.call_rooted(pending, undefined, &[])?;
    }
    Ok(c.undefined())
}

/// `_connect(port, address, callback)` once bound.
pub(crate) fn connect_now(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, port, address, callback] = captures(c)?;
    if c.is_callable_rooted(callback)? {
        let event = c.string_rooted("connect");
        call_method(c, socket, "once", &[event, callback])?;
    }
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    let resolved = closure(
        c,
        crate::host::shared_vm::operation!("dgramAfterConnectLookup"),
        &[socket, port, address, callback],
    )?;
    call_method(c, handle, "lookup", &[address, resolved])?;
    Ok(c.undefined())
}

pub(crate) fn after_connect_lookup(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [socket, port, address, callback] = captures(c)?;
    let (mut error, ip) = (arg(c, args, 0), arg(c, args, 1));
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    if is_nullish(c, handle) {
        return Ok(c.undefined());
    }
    if !c.truthy_rooted(error)? && blocked(c, state, BlockListOption::Send, ip, None)? {
        error = ip_blocked(c, ip)?;
    }
    if !c.truthy_rooted(error)? {
        let status = call_method(c, handle, "connect", &[ip, port])?;
        if c.truthy_rooted(status)? {
            error = host_port_exception(c, status, "connect", address, port)?;
        }
    }
    if c.truthy_rooted(error)? {
        set_phase(c, state, ConnectState::Disconnected)?;
        let report = closure(
            c,
            crate::host::shared_vm::operation!("dgramConnectFailed"),
            &[socket, callback, error],
        )?;
        next_tick(c, report, &[])?;
        return Ok(c.undefined());
    }
    set_phase(c, state, ConnectState::Connected)?;
    let event = c.string_rooted("connect");
    let announce = closure(
        c,
        crate::host::shared_vm::operation!("dgramEmitEvent"),
        &[socket, event],
    )?;
    next_tick(c, announce, &[])?;
    Ok(c.undefined())
}

pub(crate) fn connect_failed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, callback, error] = captures(c)?;
    if c.is_callable_rooted(callback)? {
        let event = c.string_rooted("connect");
        call_method(c, socket, "removeListener", &[event, callback])?;
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[error])?;
    } else {
        emit(c, socket, "error", &[error])?;
    }
    Ok(c.undefined())
}

pub(crate) fn emit_event(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, event] = captures(c)?;
    let event = c.to_string(event)?;
    emit(c, socket, &event, &[])?;
    Ok(c.undefined())
}

pub(crate) fn disconnect(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state(c, this)?;
    if phase::<ConnectState>(c, state)? != ConnectState::Connected {
        return Err(crate::modules::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::SOCKET_DGRAM_NOT_CONNECTED,
            "Not connected",
        ));
    }
    let handle = handle(c, state)?;
    let status = call_method(c, handle, "disconnect", &[])?;
    check(c, status, "connect")?;
    set_phase(c, state, ConnectState::Disconnected)?;
    Ok(c.undefined())
}
