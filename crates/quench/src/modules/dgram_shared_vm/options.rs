//! Socket options and queries: buffer sizes, TTL, multicast membership, ref and unref, the send queue and addresses.

use super::*;

pub(super) fn buffer_size(
    c: &mut Context<'_>,
    socket: RootId,
    size: RootId,
    receive: bool,
) -> Outcome {
    let valid = number_option(c, size)
        .is_some_and(|value| value >= 0.0 && value.fract() == 0.0 && value <= f64::from(u32::MAX));
    if !valid {
        return Err(
            crate::modules::node_errors_shared_vm::throw_coded_type_error(
                c,
                crate::modules::codes::SOCKET_BAD_BUFFER_SIZE,
                "Buffer size must be a positive integer",
            ),
        );
    }
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    let context = c.object_rooted()?;
    let receive = c.boolean(receive);
    let result = call_method(c, handle, "bufferSize", &[size, receive, context])?;
    if is_undefined(c, result) {
        return Err(
            crate::modules::util_system_error_shared_vm::coded_system_error(
                c,
                context,
                crate::modules::codes::SOCKET_BUFFER_SIZE,
                "Could not get or set buffer size",
            )?,
        );
    }
    Ok(result)
}

/// A boolean option: `handle[method](arg ? 1 : 0)`, returning `result`.
fn flag(
    c: &mut Context<'_>,
    socket: RootId,
    method: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    let enabled = c.truthy_rooted(value)?;
    let enabled = c.number(if enabled { 1.0 } else { 0.0 });
    let status = call_method(c, handle, method, &[enabled])?;
    check(c, status, method)
}

pub(crate) fn set_broadcast(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    flag(c, this, "setBroadcast", value)?;
    Ok(c.undefined())
}

pub(crate) fn set_multicast_loopback(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let value = arg(c, args, 0);
    flag(c, this, "setMulticastLoopback", value)?;
    Ok(value)
}

fn ttl(c: &mut Context<'_>, socket: RootId, method: &str, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    if number_option(c, value).is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, value, "ttl", "number",
        )?);
    }
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    let status = call_method(c, handle, method, &[value])?;
    check(c, status, method)?;
    Ok(value)
}

pub(crate) fn set_ttl(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    ttl(c, this, "setTTL", args)
}

pub(crate) fn set_multicast_ttl(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    ttl(c, this, "setMulticastTTL", args)
}

pub(crate) fn set_multicast_interface(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let handle = running_handle(c, this)?;
    let address = arg(c, args, 0);
    if c.string_text(address)?.is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            address,
            "interfaceAddress",
            "string",
        )?);
    }
    let status = call_method(c, handle, "setMulticastInterface", &[address])?;
    check(c, status, "setMulticastInterface")?;
    Ok(c.undefined())
}

fn membership(c: &mut Context<'_>, socket: RootId, method: &str, args: &[RootId]) -> Outcome {
    let handle = running_handle(c, socket)?;
    let (group, interface) = (arg(c, args, 0), arg(c, args, 1));
    if !c.truthy_rooted(group)? {
        return Err(
            crate::modules::node_errors_shared_vm::throw_coded_type_error(
                c,
                crate::modules::codes::MISSING_ARGS,
                "The \"multicastAddress\" argument must be specified",
            ),
        );
    }
    let status = call_method(c, handle, method, &[group, interface])?;
    check(c, status, method)?;
    Ok(c.undefined())
}

pub(crate) fn add_membership(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    membership(c, this, "addMembership", args)
}

pub(crate) fn drop_membership(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    membership(c, this, "dropMembership", args)
}

fn source_membership(
    c: &mut Context<'_>,
    socket: RootId,
    method: &str,
    args: &[RootId],
) -> Outcome {
    let handle = running_handle(c, socket)?;
    let [source, group, interface] = args_of(c, args);
    for (value, name) in [(source, "sourceAddress"), (group, "groupAddress")] {
        if c.string_text(value)?.is_none() {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                c, value, name, "string",
            )?);
        }
    }
    let status = call_method(c, handle, method, &[source, group, interface])?;
    check(c, status, method)?;
    Ok(c.undefined())
}

pub(crate) fn add_source_membership(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    source_membership(c, this, "addSourceSpecificMembership", args)
}

pub(crate) fn drop_source_membership(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    source_membership(c, this, "dropSourceSpecificMembership", args)
}

fn reference(c: &mut Context<'_>, socket: RootId, method: &str) -> Outcome {
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    if !is_nullish(c, handle) {
        call_method(c, handle, method, &[])?;
    }
    Ok(socket)
}

pub(crate) fn reference_method(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, this, "ref")
}

pub(crate) fn unreference_method(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, this, "unref")
}

pub(crate) fn set_recv_buffer_size(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let size = arg(c, args, 0);
    buffer_size(c, this, size, true)?;
    Ok(c.undefined())
}

pub(crate) fn set_send_buffer_size(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let size = arg(c, args, 0);
    buffer_size(c, this, size, false)?;
    Ok(c.undefined())
}

pub(crate) fn get_recv_buffer_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let zero = c.number(0.0);
    buffer_size(c, this, zero, true)
}

pub(crate) fn get_send_buffer_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let zero = c.number(0.0);
    buffer_size(c, this, zero, false)
}

fn send_queue(c: &mut Context<'_>, socket: RootId, method: &str) -> Outcome {
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    call_method(c, handle, method, &[])
}

pub(crate) fn get_send_queue_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    send_queue(c, this, "getSendQueueSize")
}

pub(crate) fn get_send_queue_count(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    send_queue(c, this, "getSendQueueCount")
}

fn name(c: &mut Context<'_>, socket: RootId, method: &str) -> Outcome {
    let handle = running_handle(c, socket)?;
    let out = c.object_rooted()?;
    let status = call_method(c, handle, method, &[out])?;
    check(c, status, method)?;
    Ok(out)
}

pub(crate) fn address(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    name(c, this, "getsockname")
}

pub(crate) fn remote_address(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    running_handle(c, this)?;
    let state = state(c, this)?;
    if phase::<ConnectState>(c, state)? != ConnectState::Connected {
        return Err(crate::modules::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::SOCKET_DGRAM_NOT_CONNECTED,
            "Not connected",
        ));
    }
    name(c, this, "getpeername")
}
