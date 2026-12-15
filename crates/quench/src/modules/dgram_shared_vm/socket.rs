//! Socket construction: the UDP handle of a socket type, the constructor options and `createSocket`.

use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};

pub(crate) fn create_socket(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let socket = intrinsics(c)?.socket;
    let (kind, listener) = (arg(c, args, 0), arg(c, args, 1));
    c.construct_rooted(socket, socket, &[kind, listener])
}

/// A UDP handle of `type`, its methods and lookup bound to the family.
fn new_handle(c: &mut Context<'_>, kind: RootId, lookup: RootId) -> Outcome {
    let family = socket_family(c, kind)?;
    let lookup = socket_lookup(c, lookup)?;
    let binding = intrinsics(c)?.binding;
    let udp = get(c, binding, "UDP")?;
    let handle = c.construct_rooted(udp, udp, &[])?;
    let family_number = c.number(family.number());
    let loopback = c.string_rooted(family.loopback());
    let resolve = closure(
        c,
        crate::host::shared_vm::operation!("dgramHandleLookup"),
        &[lookup, family_number, loopback],
    )?;
    put(c, handle, "lookup", resolve)?;
    for (name, method) in ["bind", "connect", "send"]
        .into_iter()
        .zip(family.methods())
    {
        let function = get(c, handle, method)?;
        put(c, handle, name, function)?;
    }
    Ok(handle)
}

/// The family a socket `type` names, or ERR_SOCKET_BAD_TYPE.
fn socket_family(c: &mut Context<'_>, kind: RootId) -> Result<Family, RootedError> {
    let Some(family) = c.string_text(kind)?.and_then(|text| {
        TYPES
            .iter()
            .find(|(name, _)| *name == text)
            .map(|(_, family)| *family)
    }) else {
        return Err(
            crate::modules::node_errors_shared_vm::throw_coded_type_error(
                c,
                crate::modules::codes::SOCKET_BAD_TYPE,
                "Bad socket type specified. Valid types are: udp4, udp6",
            ),
        );
    };
    Ok(family)
}

/// The `lookup` a socket resolves addresses with: the given function, else `dns.lookup`.
fn socket_lookup(c: &mut Context<'_>, lookup: RootId) -> Result<RootId, RootedError> {
    if is_undefined(c, lookup) {
        let dns = crate::host::shared_vm::commonjs::dns_module(c)?;
        return get(c, dns, "lookup");
    }
    if !c.is_callable_rooted(lookup)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, lookup, "lookup", "function",
        )?);
    }
    Ok(lookup)
}

/// `new dgram.Socket(type, listener)`.
pub(crate) fn socket_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    if c.new_target_rooted().is_none() {
        let socket = intrinsics(c)?.socket;
        return c.construct_rooted(socket, socket, args);
    }
    let emitter = c.host_function_data()?;
    c.call_rooted(emitter, this, &[])?;
    let (mut kind, listener) = (arg(c, args, 0), arg(c, args, 1));
    let state = c.object_rooted()?;
    let mut lookup = c.undefined();
    let mut options = c.undefined();
    if c.is_object_rooted(kind)? && !c.is_callable_rooted(kind)? {
        options = kind;
        kind = get(c, options, "type")?;
        lookup = get(c, options, "lookup")?;
        copy_socket_options(c, options, state)?;
    }
    let handle = new_handle(c, kind, lookup)?;
    let intrinsics = intrinsics(c)?;
    c.set_property_rooted(handle, intrinsics.owner, this, handle)?;
    put(c, this, "type", kind)?;
    if c.is_callable_rooted(listener)? {
        let event = c.string_rooted("message");
        call_method(c, this, "on", &[event, listener])?;
    }
    put(c, state, "handle", handle)?;
    let no = c.boolean(false);
    put(c, state, "receiving", no)?;
    set_phase(c, state, BindState::Unbound)?;
    set_phase(c, state, ConnectState::Disconnected)?;
    let state_member = Member::Data(Key::Rooted(intrinsics.state_slot), DataValue::Capture(0));
    install_members(c, this, &[state_member], Attrs::of(&[]), &[state])?;
    if c.is_object_rooted(options)? {
        close_on_signal(c, this, options)?;
    }
    Ok(this)
}

/// Copies the reuse flags and buffer sizes of `new Socket(options)` onto the socket's state,
/// then its block lists.
fn copy_socket_options(
    c: &mut Context<'_>,
    options: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    for name in [
        "recvBufferSize",
        "sendBufferSize",
        "reuseAddr",
        "reusePort",
        "ipv6Only",
    ] {
        let value = get(c, options, name)?;
        if BUFFER_SIZE_OPTIONS.contains(&name) && c.truthy_rooted(value)? {
            let maximum = c.number(f64::from(u32::MAX));
            crate::modules::util_shared_vm::validate_integer(
                c,
                value,
                &format!("options.{name}"),
                0.0,
                maximum,
            )?;
        }
        put(c, state, name, value)?;
    }
    for option in BlockListOption::ALL {
        copy_block_list(c, options, state, option)?;
    }
    Ok(())
}

/// Copies `options[option]` onto the socket's state, which must be a `net.BlockList`.
fn copy_block_list(
    c: &mut Context<'_>,
    options: RootId,
    state: RootId,
    option: BlockListOption,
) -> Result<(), RootedError> {
    let list = get(c, options, option.name())?;
    if !c.truthy_rooted(list)? {
        return Ok(());
    }
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    let class = get(c, net, "BlockList")?;
    let valid = call_method(c, class, "isBlockList", &[list])?;
    if !c.truthy_rooted(valid)? {
        let name = format!("options.{}", option.name());
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                list,
                &name,
                "an net.BlockList",
            )?,
        );
    }
    put(c, state, option.name(), list)
}

/// Closes the socket when `options.signal` aborts, at once if it has already aborted.
fn close_on_signal(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    let signal = get(c, options, "signal")?;
    if is_undefined(c, signal) {
        return Ok(());
    }
    crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
    let close = closure(
        c,
        crate::host::shared_vm::operation!("dgramCloseOnAbort"),
        &[this],
    )?;
    let aborted = get(c, signal, "aborted")?;
    if c.truthy_rooted(aborted)? {
        next_tick(c, close, &[])?;
    } else {
        let event = c.string_rooted("abort");
        let once = c.object_rooted()?;
        let yes = c.boolean(true);
        put(c, once, "once", yes)?;
        call_method(c, signal, "addEventListener", &[event, close, once])?;
    }
    Ok(())
}

/// `handle.lookup(address, callback)`: `lookup(address || loopback, family, callback)`.
pub(crate) fn handle_lookup(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [lookup, family, loopback] = captures(c)?;
    let (address, callback) = (arg(c, args, 0), arg(c, args, 1));
    let address = if c.truthy_rooted(address)? {
        address
    } else {
        loopback
    };
    let undefined = c.undefined();
    c.call_rooted(lookup, undefined, &[address, family, callback])
}
