//! The API object and its classes: `MessagePort`, `MessageChannel`, `MessageEvent`,
//! `BroadcastChannel` and `Worker`, with their prototypes, accessors and inspection hooks.

use super::*;
use crate::modules::keys::INSPECT_CUSTOM;

/// Build this VM's messaging classes.
pub(crate) fn build(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let api = c.null_object_rooted()?;
    let global = c.global_root()?;
    install_slots(c, api, global)?;
    install_port(c, api)?;
    let data = events_api(c)?;
    let event = get(c, data, "eventCtor")?;
    let target = get(c, data, "eventTargetCtor")?;
    install_message_event(c, api, event)?;
    install_broadcast(c, api, global, target)?;
    install_worker(c, api)?;
    Ok(api)
}

/// The API's private slots, its environment map and the ports' listener hook.
pub(super) fn install_slots(
    c: &mut Context<'_>,
    api: RootId,
    global: RootId,
) -> Result<(), RootedError> {
    for name in [member::SLOT, member::EVENT_FIELDS] {
        let symbol = c.private_symbol_rooted(Some(name));
        put(c, api, name, symbol)?;
    }
    let map = get(c, global, "Map")?;
    let environment = c.construct_rooted(map, map, &[])?;
    put(c, api, member::ENVIRONMENT, environment)?;
    let hook = c.host_function_named(
        crate::host::shared_vm::operation!("messagingPortListenerHook"),
        "kNewListener",
    )?;
    put(c, api, member::PORT_HOOK, hook)
}

/// `MessagePort` and `MessageChannel`.
pub(super) fn install_port(c: &mut Context<'_>, api: RootId) -> Result<(), RootedError> {
    let node_target = events::node_event_target(c)?;
    let port = c.host_constructor_named(
        crate::host::shared_vm::operation!("messagingPortConstructor"),
        member::MESSAGE_PORT,
    )?;
    let prototype = extend(c, port, node_target)?;
    install_port_methods(c, prototype, port)?;
    put(c, api, member::MESSAGE_PORT, port)?;
    let channel = c.host_constructor_named(
        crate::host::shared_vm::operation!("messagingChannelConstructor"),
        member::MESSAGE_CHANNEL,
    )?;
    put(c, api, member::MESSAGE_CHANNEL, channel)
}

/// The `MessagePort` prototype's methods and accessors; its `constructor` is the port itself.
pub(super) fn install_port_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    port: RootId,
) -> Result<(), RootedError> {
    let key = c.string_rooted("constructor");
    c.delete_property_rooted(prototype, key)?;
    methods(
        c,
        prototype,
        &[
            ("postMessage", marked_operation!("messagingPortPostMessage")),
            ("start", marked_operation!("messagingPortStart")),
        ],
        true,
    )?;
    c.define_data_property_rooted(prototype, key, port, true, false, true)?;
    methods(
        c,
        prototype,
        &[
            ("ref", marked_operation!("messagingPortRef")),
            ("unref", marked_operation!("messagingPortUnref")),
            ("hasRef", marked_operation!("messagingPortHasRef")),
        ],
        true,
    )?;
    handler_accessors(c, prototype)?;
    methods(
        c,
        prototype,
        &[("close", marked_operation!("messagingPortClose"))],
        true,
    )
}

/// The `on message` and `on messageerror` accessors of an event target's `prototype`.
pub(super) fn handler_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for kind in ["message", "messageerror"] {
        let data = c.string_rooted(kind);
        accessor(
            c,
            prototype,
            &format!("on{kind}"),
            marked_operation!("messagingHandlerGet"),
            Some(marked_operation!("messagingHandlerSet")),
            data,
        )?;
    }
    Ok(())
}

/// `MessageEvent`, whose fields are getters over the event's stored fields.
pub(super) fn install_message_event(
    c: &mut Context<'_>,
    api: RootId,
    event: RootId,
) -> Result<(), RootedError> {
    let message_event = c.host_constructor_named(
        crate::host::shared_vm::operation!("messagingMessageEventConstructor"),
        member::MESSAGE_EVENT,
    )?;
    let prototype = extend(c, message_event, event)?;
    for (index, name) in MESSAGE_EVENT_FIELDS.iter().enumerate() {
        let data = c.number(index as f64);
        accessor(
            c,
            prototype,
            name,
            marked_operation!("messagingMessageEventField"),
            None,
            data,
        )?;
    }
    put(c, api, member::MESSAGE_EVENT, message_event)
}

/// `BroadcastChannel`: its `name`, the handler accessors and the `util.inspect` hook.
pub(super) fn install_broadcast(
    c: &mut Context<'_>,
    api: RootId,
    global: RootId,
    target: RootId,
) -> Result<(), RootedError> {
    let channel = c.host_constructor_named(
        crate::host::shared_vm::operation!("messagingBroadcastConstructor"),
        member::BROADCAST_CHANNEL,
    )?;
    let prototype = extend(c, channel, target)?;
    let undefined = c.undefined();
    accessor(
        c,
        prototype,
        "name",
        marked_operation!("messagingBroadcastName"),
        None,
        undefined,
    )?;
    methods(
        c,
        prototype,
        &[
            ("close", marked_operation!("messagingBroadcastClose")),
            (
                "postMessage",
                marked_operation!("messagingBroadcastPostMessage"),
            ),
            ("ref", marked_operation!("messagingBroadcastRef")),
            ("unref", marked_operation!("messagingBroadcastUnref")),
        ],
        false,
    )?;
    handler_accessors(c, prototype)?;
    install_inspect_hook(c, global, prototype)?;
    put(c, api, member::BROADCAST_CHANNEL, channel)
}

/// The `util.inspect.custom` method of a `BroadcastChannel`'s prototype.
pub(super) fn install_inspect_hook(
    c: &mut Context<'_>,
    global: RootId,
    prototype: RootId,
) -> Result<(), RootedError> {
    let symbol = get(c, global, "Symbol")?;
    let registry = get(c, symbol, "for")?;
    let description = c.string_rooted(INSPECT_CUSTOM);
    let inspect_key = c.call_rooted(registry, symbol, &[description])?;
    let inspect = c.host_function_named(
        crate::host::shared_vm::operation!("messagingBroadcastInspect"),
        &format!("[{INSPECT_CUSTOM}]"),
    )?;
    c.define_data_property_rooted(prototype, inspect_key, inspect, true, false, true)?;
    Ok(())
}

/// `Worker`: an `EventEmitter` whose accessors read the worker's record.
pub(super) fn install_worker(c: &mut Context<'_>, api: RootId) -> Result<(), RootedError> {
    let emitter = crate::host::shared_vm::commonjs::events_module(c)?;
    let worker_class = c.host_constructor_named(
        crate::host::shared_vm::operation!("workerConstructor"),
        member::WORKER,
    )?;
    let prototype = extend(c, worker_class, emitter)?;
    methods(
        c,
        prototype,
        &[
            ("postMessage", marked_operation!("workerPostMessage")),
            ("terminate", marked_operation!("workerThreadTerminate")),
            ("ref", marked_operation!("workerThreadRef")),
            ("unref", marked_operation!("workerThreadUnref")),
        ],
        false,
    )?;
    install_worker_getters(c, prototype)?;
    for name in [
        "getHeapSnapshot",
        "getHeapStatistics",
        "cpuUsage",
        "startCpuProfile",
    ] {
        let function =
            c.host_function_named(crate::host::shared_vm::operation!("workerNotRunning"), name)?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(prototype, key, function, true, false, true)?;
    }
    put(c, api, member::WORKER, worker_class)
}

pub(super) fn install_worker_getters(
    c: &mut Context<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    for (index, name) in WORKER_GETTERS.iter().enumerate() {
        let data = c.number(index as f64);
        let get = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("workerGetter"),
            &format!("get {name}"),
            data,
        )?;
        let key = c.string_rooted(name);
        let undefined = c.undefined();
        let fields = DescriptorFields {
            get: Some(get),
            set: Some(undefined),
            enumerable: Some(false),
            configurable: Some(true),
            ..Default::default()
        };
        c.define_property_fields_rooted(prototype, key, fields)?;
    }
    Ok(())
}
