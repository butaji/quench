//! The `on<event>` handler attributes and the `MessageEvent` values ports deliver.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The handler table an `on<event>` attribute stores its handlers in.
pub(super) fn handlers(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    let key = member(c, member::EVENT_FIELDS)?;
    let table = c.get_property_rooted(receiver, key)?;
    if !is_undefined(c, table) {
        return Ok(table);
    }
    let table = c.null_object_rooted()?;
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[table],
    )?;
    Ok(table)
}

/// `get on<event>`: the handler, or null.
pub(crate) fn handler_get(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let kind = c.host_function_data()?;
    let kind = c.to_string(kind)?;
    let table = handlers(c, receiver)?;
    let holder = get(c, table, &kind)?;
    if is_undefined(c, holder) {
        return Ok(c.null());
    }
    let handler = get(c, holder, "handler")?;
    Ok(if c.is_callable_rooted(handler)? {
        handler
    } else {
        c.null()
    })
}

/// `set on<event>(handler)` (`defineEventHandler`): the first function registers a listener
/// that calls the current handler; later assignments only replace the handler.
pub(crate) fn handler_set(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let kind = c.host_function_data()?;
    let kind_text = c.to_string(kind)?;
    let value = arg(c, args, 0);
    let table = handlers(c, receiver)?;
    let holder = get(c, table, &kind_text)?;
    if !is_undefined(c, holder) {
        put(c, holder, "handler", value)?;
        return Ok(c.undefined());
    }
    if !c.is_callable_rooted(value)? {
        return Ok(c.undefined());
    }
    let holder = c.null_object_rooted()?;
    put(c, holder, "handler", value)?;
    put(c, table, &kind_text, holder)?;
    let wrapper = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("eventHandlerInvoke"),
        "eventHandler",
        holder,
    )?;
    let add = get(c, receiver, "addEventListener")?;
    c.call_rooted(add, receiver, &[kind, wrapper])?;
    Ok(c.undefined())
}

/// `new MessageEvent(type, { data, origin, lastEventId, source, ports })`.
pub(crate) fn message_event_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let kind = arg(c, args, 0);
    events::event_constructor(c, receiver, &[kind])?;
    let init = arg(c, args, 1);
    let fields = c.null_object_rooted()?;
    for name in MESSAGE_EVENT_FIELDS {
        let value = if c.is_object_rooted(init)? {
            get(c, init, name)?
        } else {
            c.undefined()
        };
        let value = match (name, is_undefined(c, value)) {
            ("data" | "source", true) => c.null(),
            ("origin" | "lastEventId", true) => c.string_rooted(""),
            ("ports", true) => c.array_rooted(&[])?,
            _ => value,
        };
        put(c, fields, name, value)?;
    }
    let key = member(c, member::EVENT_FIELDS)?;
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[fields],
    )?;
    Ok(receiver)
}

pub(crate) fn message_event_field(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let index = c.host_function_data()?;
    let index = c.to_number(index)? as usize;
    let key = member(c, member::EVENT_FIELDS)?;
    let fields = if c.is_object_rooted(receiver)? {
        c.get_property_rooted(receiver, key)?
    } else {
        c.undefined()
    };
    if is_undefined(c, fields) {
        return Err(events::invalid_this(
            c,
            "Value of \"this\" must be of type MessageEvent",
        ));
    }
    get(
        c,
        fields,
        MESSAGE_EVENT_FIELDS[index.min(MESSAGE_EVENT_FIELDS.len() - 1)],
    )
}

/// Deliver a received message to `target`: Node-style listeners get the value, DOM ones a
/// MessageEvent carrying it and the transferred ports.
pub(crate) fn dispatch_message(
    c: &mut Context<'_>,
    target: RootId,
    value: RootId,
    ports: RootId,
) -> Result<(), RootedError> {
    let kind = c.string_rooted(MESSAGE_EVENT_TYPE);
    let make = |c: &mut Context<'_>| {
        let class = member(c, member::MESSAGE_EVENT)?;
        let init = c.object_rooted()?;
        put(c, init, "data", value)?;
        put(c, init, "ports", ports)?;
        c.construct_rooted(class, class, &[kind, init])
    };
    events::hybrid_dispatch(c, target, value, kind, None, &make)
}

/// A closed port's 'close'.
pub(crate) fn dispatch_close(c: &mut Context<'_>, port: RootId) -> Result<(), RootedError> {
    let kind = c.string_rooted("close");
    let undefined = c.undefined();
    let make = |c: &mut Context<'_>| {
        let data = events_api(c)?;
        let event = get(c, data, "eventCtor")?;
        c.construct_rooted(event, event, &[kind])
    };
    events::hybrid_dispatch(c, port, undefined, kind, None, &make)
}
