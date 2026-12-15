//! `BroadcastChannel` operations: its name record, subscription, posting and references.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::handle_state::RefState;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `new BroadcastChannel(name)`.
pub(crate) fn broadcast_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, member::BROADCAST_CHANNEL, None)?;
    if args.is_empty() {
        return Err(events::missing_args(c, &["name"]));
    }
    let name = events::to_dom_string(c, args[0])?;
    events::initialize_node_target(c, receiver)?;
    let text = c.to_string(name)?;
    let id = super::super::subscribe(c, receiver, &text)?;
    let record = c.null_object_rooted()?;
    put(c, record, broadcast::NAME, name)?;
    let id = c.number(id as f64);
    put(c, record, broadcast::PORT, id)?;
    set_slot(c, receiver, record)?;
    let hook = member(c, member::PORT_HOOK)?;
    let data = events_api(c)?;
    let key = get(c, data, events::LISTENER_HOOK_SLOT)?;
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[hook],
    )?;
    Ok(receiver)
}

pub(super) fn broadcast_record(
    c: &mut Context<'_>,
    receiver: RootId,
) -> Result<RootId, RootedError> {
    let record = slot(c, receiver)?;
    let channel = member(c, member::BROADCAST_CHANNEL)?;
    match record {
        Some(record) if c.instance_of_rooted(receiver, channel)? => Ok(record),
        _ => Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_THIS,
            "Value of \"this\" must be of type BroadcastChannel",
        )),
    }
}

/// The port id of an open broadcast channel.
pub(super) fn broadcast_port(
    c: &mut Context<'_>,
    receiver: RootId,
) -> Result<Option<u64>, RootedError> {
    let channel = member(c, member::BROADCAST_CHANNEL)?;
    if !c.is_object_rooted(receiver)? || !c.instance_of_rooted(receiver, channel)? {
        return Ok(None);
    }
    let Some(record) = slot(c, receiver)? else {
        return Ok(None);
    };
    let id = get(c, record, broadcast::PORT)?;
    Ok(c.rooted_value(id)
        .and_then(|id| id.as_number())
        .map(|id| id as u64))
}

/// `[util.inspect.custom](depth, options)`: `BroadcastChannel { name, active }`.
pub(crate) fn broadcast_inspect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let record = broadcast_record(c, receiver)?;
    let name = get(c, record, broadcast::NAME)?;
    let active = broadcast_port(c, receiver)?.is_some();
    let active = c.boolean(active);
    let data = c.object_rooted()?;
    put(c, data, "name", name)?;
    put(c, data, "active", active)?;
    crate::modules::webstreams_shared_vm::custom_inspect(
        c,
        receiver,
        member::BROADCAST_CHANNEL,
        data,
        args,
    )
}

pub(crate) fn broadcast_name(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let record = broadcast_record(c, receiver)?;
    get(c, record, broadcast::NAME)
}

pub(crate) fn broadcast_close(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let record = broadcast_record(c, receiver)?;
    if let Some(id) = broadcast_port(c, receiver)? {
        super::super::unsubscribe(c, id);
        let undefined = c.undefined();
        put(c, record, broadcast::PORT, undefined)?;
    }
    Ok(c.undefined())
}

pub(crate) fn broadcast_post_message(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    broadcast_record(c, receiver)?;
    if args.is_empty() {
        return Err(events::missing_args(c, &["message"]));
    }
    let Some(id) = broadcast_port(c, receiver)? else {
        let message = c.string_rooted(BROADCAST_CLOSED);
        let name = c.string_rooted(INVALID_STATE_ERROR);
        let error = crate::modules::dom_exception_shared_vm::create(c, message, name)?;
        return Err(c.throw(error));
    };
    super::super::broadcast(c, id, args[0])?;
    Ok(c.undefined())
}

pub(super) fn broadcast_reference(
    c: &mut Context<'_>,
    receiver: RootId,
    referenced: bool,
) -> Result<RootId, RootedError> {
    broadcast_record(c, receiver)?;
    if let Some(id) = broadcast_port(c, receiver)? {
        super::super::with_port(c, id, |port| port.referenced = RefState::from(referenced));
    }
    Ok(receiver)
}

pub(crate) fn broadcast_ref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    broadcast_reference(c, receiver, true)
}

pub(crate) fn broadcast_unref(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    broadcast_reference(c, receiver, false)
}
