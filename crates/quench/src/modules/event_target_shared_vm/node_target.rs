//! The `NodeEventTarget` class: an EventTarget with EventEmitter-style methods, whose
//! Node-style listeners receive an event's value rather than the event.
use crate::modules::event_target_shared_vm::{DataValue, Key, Member};
use super::class::{Attrs, MethodData, install_members};
use super::dispatch::hybrid_dispatch;
use super::registry::{
    add_listener, listener_count, listener_options, listener_registers, remove_listener,
};
use super::target::{event_target_constructor, initialize_target};
use super::*;

/// `NodeEventTarget.prototype`'s methods in Node's order; data is a `NodeMethod`.
const NODE_TARGET_MEMBERS: [Member; 11] = [
    Member::method(
        "setMaxListeners",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::SetMaxListeners as u8 as f64),
    ),
    Member::method(
        "getMaxListeners",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::GetMaxListeners as u8 as f64),
    ),
    Member::method(
        "eventNames",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::EventNames as u8 as f64),
    ),
    Member::method(
        "listenerCount",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::ListenerCount as u8 as f64),
    ),
    Member::method(
        "off",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::Off as u8 as f64),
    ),
    Member::method(
        "removeListener",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::Off as u8 as f64),
    ),
    Member::method(
        "on",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::On as u8 as f64),
    ),
    Member::method(
        "addListener",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::On as u8 as f64),
    ),
    Member::method(
        "emit",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::Emit as u8 as f64),
    ),
    Member::method(
        "once",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::Once as u8 as f64),
    ),
    Member::method(
        "removeAllListeners",
        crate::host::shared_vm::marked_operation!("nodeEventTargetMethod"),
        MethodData::Index(NodeMethod::RemoveAllListeners as u8 as f64),
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum NodeMethod {
    SetMaxListeners,
    GetMaxListeners,
    EventNames,
    ListenerCount,
    Off,
    On,
    Emit,
    Once,
    RemoveAllListeners,
}

impl NodeMethod {
    const ALL: [NodeMethod; 9] = [
        NodeMethod::SetMaxListeners,
        NodeMethod::GetMaxListeners,
        NodeMethod::EventNames,
        NodeMethod::ListenerCount,
        NodeMethod::Off,
        NodeMethod::On,
        NodeMethod::Emit,
        NodeMethod::Once,
        NodeMethod::RemoveAllListeners,
    ];
}

/// The `NodeEventTarget` class (lib/internal/event_target.js): an EventTarget with
/// EventEmitter-style methods, whose Node-style listeners receive an event's value rather
/// than the event. Built once.
pub(crate) fn node_event_target(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0builtin:NodeEventTarget", |c| {
        let data = crate::modules::events_shared_vm::event_family(c)?;
        let base = get(c, data, "eventTargetCtor")?;
        let class = c.host_constructor_named(
            crate::host::shared_vm::operation!("nodeEventTargetConstructor"),
            "NodeEventTarget",
        )?;
        c.set_prototype_rooted(class, base)?;
        let prototype = get(c, class, "prototype")?;
        let base_prototype = get(c, base, "prototype")?;
        c.set_prototype_rooted(prototype, base_prototype)?;
        install_members(c, prototype, &NODE_TARGET_MEMBERS, Attrs::HIDDEN, &[])?;
        install_members(
            c,
            class,
            &[
                Member::Data(Key::Name("prototype"), DataValue::Capture(0)),
            ],
            Attrs::of(&[]),
            &[prototype],
        )?;
        Ok(class)
    })
}

/// `new NodeEventTarget()`.
pub(crate) fn node_event_target_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    event_target_constructor(c, receiver, args)
}

/// Makes `object` a NodeEventTarget instance's state, as its constructor would.
pub(crate) fn initialize_node_target(
    c: &mut Context<'_>,
    object: RootId,
) -> Result<(), RootedError> {
    let data = api(c)?;
    let maximum = get(c, data, "defaultMaxListeners")?;
    initialize_target(c, object, maximum)
}

/// The NodeEventTarget methods, by their `NodeMethod` data.
pub(crate) fn node_event_target_method(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    let method = NodeMethod::ALL[index.min(NodeMethod::ALL.len() - 1)];
    let table = receiver_slot(c, receiver, TARGET_SLOT, "NodeEventTarget")?;
    let first = arg(c, args, 0);
    match method {
        NodeMethod::SetMaxListeners => set_max_listeners(c, receiver, first),
        NodeMethod::GetMaxListeners => get_max_listeners(c, receiver),
        NodeMethod::EventNames => {
            let keys = c.own_keys_rooted(table)?;
            c.array_rooted(&keys)
        }
        NodeMethod::ListenerCount => {
            let kind = to_dom_string(c, first)?;
            let count = listener_count(c, receiver, kind)?;
            Ok(c.number(count))
        }
        NodeMethod::Off => off(c, receiver, first, args),
        NodeMethod::On => on_or_once(c, receiver, table, first, args, false),
        NodeMethod::Once => on_or_once(c, receiver, table, first, args, true),
        NodeMethod::Emit => emit(c, receiver, first, args),
        NodeMethod::RemoveAllListeners => remove_all_listeners(c, receiver, table, first),
    }
}

/// `setMaxListeners(n)`: stores `n` under the target's limit key.
fn set_max_listeners(
    c: &mut Context<'_>,
    receiver: RootId,
    value: RootId,
) -> Result<RootId, RootedError> {
    let api = api(c)?;
    let key = get(c, api, "maxKey")?;
    install_members(
        c,
        receiver,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    Ok(c.undefined())
}

/// `getMaxListeners()`: the target's limit.
fn get_max_listeners(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    let api = api(c)?;
    let key = get(c, api, "maxKey")?;
    c.get_property_rooted(receiver, key)
}

/// `off(type, listener)` and `removeListener`: removes the non-capturing registration.
fn off(
    c: &mut Context<'_>,
    receiver: RootId,
    first: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let listener = arg(c, args, 1);
    if listener_registers(c, listener)? {
        let kind = to_dom_string(c, first)?;
        remove_listener(c, receiver, kind, listener, false)?;
    }
    Ok(receiver)
}

/// `on(type, listener, options)` and `once`: registers a Node-style listener, once for `once`.
fn on_or_once(
    c: &mut Context<'_>,
    receiver: RootId,
    table: RootId,
    first: RootId,
    args: &[RootId],
    once: bool,
) -> Result<RootId, RootedError> {
    let listener = arg(c, args, 1);
    let options = arg(c, args, LISTENER_OPTIONS_ARG);
    let mut options = listener_options(c, options)?;
    options.node_style = true;
    options.once |= once;
    if listener_registers(c, listener)? {
        let kind = to_dom_string(c, first)?;
        add_listener(c, receiver, table, kind, listener, &options)?;
    }
    Ok(receiver)
}

/// `emit(type, value, ...)`: dispatches to the type's listeners and reports whether it had any.
fn emit(
    c: &mut Context<'_>,
    receiver: RootId,
    first: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if c.string_text(first)?.is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, first, "type", "string",
        )?);
    }
    let had_listeners = listener_count(c, receiver, first)? > 0.0;
    let value = arg(c, args, 1);
    let make_event = |c: &mut Context<'_>| {
        let data = api(c)?;
        let event = get(c, data, "eventCtor")?;
        c.construct_rooted(event, event, &[first])
    };
    hybrid_dispatch(c, receiver, value, first, None, &make_event)?;
    Ok(c.boolean(had_listeners))
}

/// `removeAllListeners(type?)`: drops the type's records, or every type's when none is given.
fn remove_all_listeners(
    c: &mut Context<'_>,
    receiver: RootId,
    table: RootId,
    first: RootId,
) -> Result<RootId, RootedError> {
    let keys = if is_undefined(c, first) {
        c.own_keys_rooted(table)?
    } else {
        vec![to_dom_string(c, first)?]
    };
    for key in keys {
        c.delete_property_rooted(table, key)?;
    }
    Ok(receiver)
}
