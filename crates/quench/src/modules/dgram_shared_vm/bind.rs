//! `bind`: the address resolved, the handle bound and listening started.

use super::*;

/// `bind(port, address, callback)` / `bind(options, callback)`.
pub(crate) fn bind(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let handle = running_handle(c, this)?;
    let state = state(c, this)?;
    if phase::<BindState>(c, state)? != BindState::Unbound {
        return Err(crate::modules::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::SOCKET_ALREADY_BOUND,
            "Socket is already bound",
        ));
    }
    set_phase(c, state, BindState::Binding)?;
    if let Some(&callback) = args.last() {
        once_bound(c, this, callback)?;
    }
    let (port, address) = bind_target(c, args)?;
    let address = if c.truthy_rooted(address)? {
        address
    } else {
        default_bind_address(c, this)?
    };
    let bound = closure(
        c,
        crate::host::shared_vm::operation!("dgramAfterBindLookup"),
        &[this, port],
    )?;
    call_method(c, handle, "lookup", &[address, bound])?;
    Ok(this)
}

/// Runs `bind`'s callback on the next `listening`; an `error` first removes it.
fn once_bound(c: &mut Context<'_>, this: RootId, callback: RootId) -> Result<(), RootedError> {
    if !c.is_callable_rooted(callback)? {
        return Ok(());
    }
    let pair = c.array_rooted(&[])?;
    let remove = closure(
        c,
        crate::host::shared_vm::operation!("dgramBindRemove"),
        &[this, pair],
    )?;
    let listening = closure(
        c,
        crate::host::shared_vm::operation!("dgramBindListening"),
        &[this, pair, callback],
    )?;
    put(c, pair, "0", remove)?;
    put(c, pair, "1", listening)?;
    let error_event = c.string_rooted("error");
    call_method(c, this, "on", &[error_event, remove])?;
    let listening_event = c.string_rooted("listening");
    call_method(c, this, "on", &[listening_event, listening])?;
    Ok(())
}

/// The `(port, address)` a `bind` names, from its options object or its positional arguments.
fn bind_target(c: &mut Context<'_>, args: &[RootId]) -> Result<(RootId, RootId), RootedError> {
    let first = arg(c, args, 0);
    if c.is_object_rooted(first)? && !c.is_callable_rooted(first)? {
        let address = get(c, first, "address")?;
        return Ok((get(c, first, "port")?, address));
    }
    let address = arg(c, args, 1);
    let address = if c.is_callable_rooted(address)? {
        c.undefined()
    } else {
        address
    };
    Ok((first, address))
}

/// The wildcard address a socket binds when none is given: `0.0.0.0`, or `::` for udp6.
fn default_bind_address(c: &mut Context<'_>, this: RootId) -> Result<RootId, RootedError> {
    let kind = get(c, this, "type")?;
    let family = if c.string_text(kind)?.as_deref() == Some("udp6") {
        TYPES[1].1
    } else {
        TYPES[0].1
    };
    Ok(c.string_rooted(family.any()))
}

pub(crate) fn bind_remove(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, pair] = captures(c)?;
    let remove = get(c, pair, "0")?;
    let listening = get(c, pair, "1")?;
    let error_event = c.string_rooted("error");
    call_method(c, socket, "removeListener", &[error_event, remove])?;
    let listening_event = c.string_rooted("listening");
    call_method(c, socket, "removeListener", &[listening_event, listening])?;
    Ok(c.undefined())
}

pub(crate) fn bind_listening(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, pair, callback] = captures(c)?;
    let remove = get(c, pair, "0")?;
    c.call_rooted(remove, socket, &[])?;
    c.call_rooted(callback, socket, &[])
}

/// The bind's address resolved: bind the handle and start listening.
pub(crate) fn after_bind_lookup(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [socket, port] = captures(c)?;
    let (error, ip) = (arg(c, args, 0), arg(c, args, 1));
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    if is_nullish(c, handle) {
        return Ok(c.undefined());
    }
    if c.truthy_rooted(error)? {
        set_phase(c, state, BindState::Unbound)?;
        emit(c, socket, "error", &[error])?;
        return Ok(c.undefined());
    }
    let flags = bind_flags(c, state)?;
    let bound_port = if c.truthy_rooted(port)? {
        port
    } else {
        c.number(0.0)
    };
    let status = call_method(c, handle, "bind", &[ip, bound_port, flags])?;
    if c.truthy_rooted(status)? {
        let error = host_port_exception(c, status, "bind", ip, port)?;
        set_phase(c, state, BindState::Unbound)?;
        emit(c, socket, "error", &[error])?;
        return Ok(c.undefined());
    }
    start_listening(c, socket)?;
    Ok(c.undefined())
}

/// The `udp_wrap` flags the socket's reuse and IPv6-only options select.
fn bind_flags(c: &mut Context<'_>, state: RootId) -> Outcome {
    let binding = intrinsics(c)?.binding;
    let constants = get(c, binding, "constants")?;
    let mut flags = 0u32;
    for (option, flag) in FLAG_OPTIONS {
        let enabled = get(c, state, option)?;
        if c.truthy_rooted(enabled)? {
            let value = get(c, constants, flag)?;
            flags |= number_option(c, value).unwrap_or(0.0) as u32;
        }
    }
    Ok(c.number(f64::from(flags)))
}

/// Bind an unbound socket to an ephemeral port before it sends or connects.
pub(super) fn bind_implicitly(
    c: &mut Context<'_>,
    socket: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    if phase::<BindState>(c, state)? == BindState::Unbound {
        let options = c.object_rooted()?;
        let zero = c.number(0.0);
        put(c, options, "port", zero)?;
        let yes = c.boolean(true);
        put(c, options, "exclusive", yes)?;
        let null = c.null();
        bind(c, socket, &[options, null])?;
    }
    Ok(())
}
