//! `MessagePort` and `MessageChannel` operations: the port id slot, transfer lists, posting,
//! receipt, and reference and listener state.

use super::broadcast_channel::*;
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::handle_state::RefState;
use crate::modules::handle_state::RefState;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// The port id of `value`, when it is a MessagePort of this VM.
pub(super) fn port_id(c: &mut Context<'_>, value: RootId) -> Result<Option<u64>, RootedError> {
    let port = member(c, member::MESSAGE_PORT)?;
    if !c.is_object_rooted(value)? || !c.instance_of_rooted(value, port)? {
        return Ok(None);
    }
    let id = slot(c, value)?;
    Ok(id
        .and_then(|id| c.rooted_value(id))
        .and_then(|id| id.as_number())
        .map(|id| id as u64))
}

pub(super) fn receiver_port(c: &mut Context<'_>, receiver: RootId) -> Result<u64, RootedError> {
    match port_id(c, receiver)? {
        Some(id) => Ok(id),
        None => {
            let error = c.type_error_rooted("Illegal invocation")?;
            Err(c.throw(error))
        }
    }
}

/// A new MessagePort object for port `id`.
pub(crate) fn create_port(c: &mut Context<'_>, id: u64) -> Result<RootId, RootedError> {
    let port = member(c, member::MESSAGE_PORT)?;
    let prototype = get(c, port, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    events::initialize_node_target(c, object)?;
    let id = c.number(id as f64);
    set_slot(c, object, id)?;
    let hook = member(c, member::PORT_HOOK)?;
    let data = events_api(c)?;
    let key = get(c, data, events::LISTENER_HOOK_SLOT)?;
    install_members(
        c,
        object,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[hook],
    )?;
    emit_init(c, object, PORT_RESOURCE)?;
    Ok(object)
}

/// `new MessagePort()`: ports are made only by channels and transfers.
pub(crate) fn port_constructor(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::CONSTRUCT_CALL_INVALID,
        "Constructor cannot be called",
    ))
}

/// The transfer list of `postMessage(value, transferList)` or of a Worker's options: an
/// iterable, or an object whose `transfer` is one.
pub(super) fn transfer_list(
    c: &mut Context<'_>,
    list: RootId,
    unwrap_options: bool,
) -> Result<Vec<RootId>, RootedError> {
    if is_undefined(c, list) {
        return Ok(Vec::new());
    }
    let mut list = list;
    if unwrap_options && !is_iterable(c, list)? && c.is_object_rooted(list)? {
        let transfer = get(c, list, "transfer")?;
        if !is_undefined(c, transfer) {
            list = transfer;
        }
    }
    if !is_iterable(c, list)? {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "Optional transferList argument must be an iterable",
        ));
    }
    let iterator = c.iterator_rooted(list)?;
    let mut items = Vec::new();
    while let Some(item) = c.iterator_step_rooted(&iterator)? {
        items.push(item);
    }
    Ok(items)
}

pub(super) fn is_iterable(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if is_nullish(c, value) {
        return Ok(false);
    }
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator = get(c, symbol, "iterator")?;
    let method = c.get_property_rooted(value, iterator)?;
    c.is_callable_rooted(method)
}

pub(super) fn split_transfers(
    c: &mut Context<'_>,
    items: Vec<RootId>,
) -> Result<Transfers, RootedError> {
    let mut transfers = Transfers {
        buffers: Vec::new(),
        ports: Vec::new(),
    };
    for item in items {
        match port_id(c, item)? {
            Some(id) => transfers.ports.push((item, id)),
            None => transfers.buffers.push(item),
        }
    }
    Ok(transfers)
}

/// `port.postMessage(value, transferList)`.
pub(crate) fn port_post_message(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver_port(c, receiver)?;
    let value = arg(c, args, 0);
    let list = arg(c, args, 1);
    let items = transfer_list(c, list, true)?;
    let transfers = split_transfers(c, items)?;
    super::super::post(c, id, value, transfers)?;
    Ok(c.undefined())
}

pub(crate) fn port_start(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver_port(c, receiver)?;
    super::super::with_port(c, id, |port| port.started.start());
    Ok(c.undefined())
}

pub(crate) fn port_close(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver_port(c, receiver)?;
    super::super::with_port(c, id, |port| {
        if port.liveness.begin_closing() {
            port.endpoint.close();
        }
    });
    Ok(c.undefined())
}

pub(super) fn set_referenced(
    c: &mut Context<'_>,
    receiver: RootId,
    referenced: bool,
) -> Result<RootId, RootedError> {
    let id = receiver_port(c, receiver)?;
    super::super::with_port(c, id, |port| port.referenced = RefState::from(referenced));
    Ok(c.undefined())
}

pub(crate) fn port_ref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_referenced(c, receiver, true)
}

pub(crate) fn port_unref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_referenced(c, receiver, false)
}

pub(crate) fn port_has_ref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver_port(c, receiver)?;
    let referenced = state(c)
        .borrow()
        .modules
        .messaging
        .ports
        .get(&id)
        .is_some_and(|port| port.referenced.has_ref() && port.liveness.is_open());
    Ok(c.boolean(referenced))
}

/// `setupPortReferencing`: a port with 'message' listeners is referenced and started; one
/// whose last listener left is unreferenced.
pub(crate) fn port_listener_hook(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let kind = arg(c, args, 0);
    if c.string_text(kind)?.as_deref() != Some(MESSAGE_EVENT_TYPE) {
        return Ok(c.undefined());
    }
    let size = arg(c, args, 1);
    let size = c.to_number(size)?;
    let Some(id) = port_id(c, receiver)?.or(broadcast_port(c, receiver)?) else {
        return Ok(c.undefined());
    };
    super::super::with_port(c, id, |port| {
        port.referenced = RefState::from(size > 0.0);
        if size > 0.0 {
            port.started.start();
        }
    });
    Ok(c.undefined())
}

/// `new MessageChannel()`: two entangled ports as `port1` and `port2`.
pub(crate) fn channel_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, member::MESSAGE_CHANNEL, None)?;
    let (first, second) = super::super::channel(c)?;
    for (name, port) in [("port1", first), ("port2", second)] {
        let key = c.string_rooted(name);
        install_members(
            c,
            receiver,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[port],
        )?;
    }
    Ok(receiver)
}

/// `receiveMessageOnPort(port)`.
pub(crate) fn receive_message_on_port(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let port = arg(c, args, 0);
    let Some(id) = port_id(c, port)? else {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "The \"port\" argument must be a MessagePort instance",
        ));
    };
    super::super::receive(c, id)
}
