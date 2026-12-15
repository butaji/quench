//! The channel classes and the module object: the method tables, the prototypes, the exports and the module's own intrinsics.

use super::*;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, DataValue, Key, Member, Method, MethodData, WellKnown,
    install_members,
};

/// `Channel.prototype` members in Node's order; `hasSubscribers` answers the captured
/// flag. `ActiveChannel.prototype` shares the operations with its own lengths.
const CHANNEL_MEMBERS: [Member; 7] = [
    Member::Method(
        Method::named(
            "subscribe",
            marked_operation!("diagnosticsChannelSubscribe"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "unsubscribe",
            marked_operation!("diagnosticsChannelUnsubscribe"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Method(
        Method::named(
            "bindStore",
            marked_operation!("diagnosticsChannelBindStore"),
            MethodData::Plain,
        )
        .with_length(2),
    ),
    Member::Method(
        Method::named(
            "unbindStore",
            marked_operation!("diagnosticsChannelUnbindStore"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Accessor(Accessor {
        key: Key::Name("hasSubscribers"),
        getter: marked_operation!("diagnosticsChannelHasSubscribers"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    }),
    Member::Method(
        Method::named(
            "publish",
            marked_operation!("diagnosticsChannelPublish"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Method(
        Method::named(
            "runStores",
            marked_operation!("diagnosticsChannelRunStores"),
            MethodData::Plain,
        )
        .with_length(3),
    ),
];

const ACTIVE_CHANNEL_MEMBERS: [Member; 7] = [
    Member::Method(
        Method::named(
            "subscribe",
            marked_operation!("diagnosticsChannelSubscribe"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "unsubscribe",
            marked_operation!("diagnosticsChannelUnsubscribe"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "bindStore",
            marked_operation!("diagnosticsChannelBindStore"),
            MethodData::Plain,
        )
        .with_length(2),
    ),
    Member::Method(
        Method::named(
            "unbindStore",
            marked_operation!("diagnosticsChannelUnbindStore"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Accessor(Accessor {
        key: Key::Name("hasSubscribers"),
        getter: marked_operation!("diagnosticsChannelHasSubscribers"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    }),
    Member::Method(
        Method::named(
            "publish",
            marked_operation!("diagnosticsChannelPublish"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "runStores",
            marked_operation!("diagnosticsChannelRunStores"),
            MethodData::Plain,
        )
        .with_length(3),
    ),
];

/// `TracingChannel.prototype`: its `hasSubscribers` getter (the captured `undefined`), then the trace methods.
const TRACING_MEMBERS: [Member; 6] = [
    Member::Accessor(Accessor {
        key: Key::Name("hasSubscribers"),
        getter: marked_operation!("diagnosticsTracingHasSubscribers"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    }),
    Member::Method(
        Method::named(
            "subscribe",
            marked_operation!("diagnosticsTracingSubscribe"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "unsubscribe",
            marked_operation!("diagnosticsTracingUnsubscribe"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "traceSync",
            marked_operation!("diagnosticsTraceSync"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "tracePromise",
            marked_operation!("diagnosticsTracePromise"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "traceCallback",
            marked_operation!("diagnosticsTraceCallback"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
];

/// The module's functions after `channel`, in Node's export order.
const FUNCTIONS: [Member; 5] = [
    Member::Method(
        Method::named(
            "channel",
            marked_operation!("diagnosticsChannel"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "hasSubscribers",
            marked_operation!("diagnosticsHasSubscribers"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "subscribe",
            marked_operation!("diagnosticsSubscribe"),
            MethodData::Plain,
        )
        .with_length(2),
    ),
    Member::Method(
        Method::named(
            "tracingChannel",
            marked_operation!("diagnosticsTracingChannel"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "unsubscribe",
            marked_operation!("diagnosticsUnsubscribe"),
            MethodData::Plain,
        )
        .with_length(2),
    ),
];

/// A class as a declaration makes it: `length` read-only and `prototype` read-only, with the
/// prototype's methods installed by the caller.
fn class(
    c: &mut Context<'_>,
    name: &str,
    constructor: quench_runtime::HostFunctionId,
    length: f64,
) -> Outcome {
    let class = c.host_constructor_named(constructor, name)?;
    let length = c.number(length);
    let prototype = get(c, class, "prototype")?;
    install_members(
        c,
        class,
        &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[length],
    )?;
    install_members(
        c,
        class,
        &[Member::Data(Key::Name("prototype"), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    Ok(class)
}

/// A channel prototype: Node's members, `hasSubscribers` answering `active`.
fn channel_prototype(
    c: &mut Context<'_>,
    class: RootId,
    members: &[Member],
    active: bool,
) -> Outcome {
    let prototype = get(c, class, "prototype")?;
    let active = c.boolean(active);
    install_members(c, prototype, members, Attrs::HIDDEN, &[active])?;
    Ok(prototype)
}

fn intrinsic(c: &mut Context<'_>, holder: RootId, name: &str) -> Outcome {
    match c.startup_data_property_rooted(holder, name) {
        Some(value) => Ok(value),
        None => get(c, holder, name),
    }
}

/// The module's exports, in Node's order; the classes and intrinsics it uses are kept in
/// the group's data.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    if let Some(module) = node_state(c).borrow().modules.diagnostics.module {
        return Ok(module);
    }
    let api = c.null_object_rooted()?;
    let slot = c.private_symbol_rooted(Some("diagnostics channel key"));
    put(c, api, api::SLOT, slot)?;
    let global = c.global_root()?;
    keyed_collections(c, api, global)?;
    promise_members(c, api, global)?;
    let channel_class = channel_classes(c, api)?;
    tracing_class(c, api)?;
    let retained = c.retain(api)?;
    node_state(c).borrow_mut().modules.diagnostics.api = Some(retained);
    let module = c.object_rooted()?;
    define_functions(c, module)?;
    put(c, module, "Channel", channel_class)?;
    let retained = c.retain(module)?;
    node_state(c).borrow_mut().modules.diagnostics.module = Some(retained);
    Ok(module)
}

/// `Map` and the `SafeMap` bound stores are kept in, and the channels `Map`'s members.
fn keyed_collections(c: &mut Context<'_>, api: RootId, global: RootId) -> Result<(), RootedError> {
    let map = intrinsic(c, global, "Map")?;
    let map_prototype = intrinsic(c, map, "prototype")?;
    put(c, api, api::MAP, map)?;
    for (member, method) in [
        (api::MAP_GET, "get"),
        (api::MAP_SET, "set"),
        (api::MAP_DELETE, "delete"),
    ] {
        let function = intrinsic(c, map_prototype, method)?;
        put(c, api, member, function)?;
    }
    let channels = c.construct_rooted(map, map, &[])?;
    put(c, api, api::CHANNELS, channels)?;
    // Node keeps bound stores in a `SafeMap`, a `Map` its inspection names so.
    let store_map = class(
        c,
        "SafeMap",
        crate::host::shared_vm::operation!("diagnosticsInertConstructor"),
        0.0,
    )?;
    let store_map_prototype = get(c, store_map, "prototype")?;
    c.set_prototype_rooted(store_map_prototype, map_prototype)?;
    put(c, api, api::STORE_MAP_PROTOTYPE, store_map_prototype)
}

/// The `Promise` members a traced promise calls: `resolve`, `reject` and `then`.
fn promise_members(c: &mut Context<'_>, api: RootId, global: RootId) -> Result<(), RootedError> {
    let promise = intrinsic(c, global, "Promise")?;
    put(c, api, api::PROMISE, promise)?;
    let promise_prototype = intrinsic(c, promise, "prototype")?;
    for (member, holder, method) in [
        (api::PROMISE_RESOLVE, promise, "resolve"),
        (api::PROMISE_REJECT, promise, "reject"),
        (api::PROMISE_THEN, promise_prototype, "then"),
    ] {
        let function = intrinsic(c, holder, method)?;
        put(c, api, member, function)?;
    }
    Ok(())
}

/// `Channel` and `ActiveChannel`: their prototypes and `Channel[Symbol.hasInstance]`.
fn channel_classes(c: &mut Context<'_>, api: RootId) -> Result<RootId, RootedError> {
    let channel_class = class(
        c,
        "Channel",
        crate::host::shared_vm::operation!("diagnosticsChannelConstructor"),
        1.0,
    )?;
    let prototype = channel_prototype(c, channel_class, &CHANNEL_MEMBERS, false)?;
    put(c, api, api::CHANNEL_PROTOTYPE, prototype)?;
    put(c, api, api::CHANNEL_CLASS, channel_class)?;
    install_members(
        c,
        channel_class,
        &[Member::Method(Method::keyed(
            Key::Symbol(WellKnown::HasInstance),
            crate::host::shared_vm::marked_operation!("diagnosticsChannelHasInstance"),
            MethodData::Plain,
        ))],
        Attrs::HIDDEN,
        &[],
    )?;
    let active_class = class(
        c,
        "ActiveChannel",
        crate::host::shared_vm::operation!("diagnosticsInertConstructor"),
        0.0,
    )?;
    let active = channel_prototype(c, active_class, &ACTIVE_CHANNEL_MEMBERS, true)?;
    put(c, api, api::ACTIVE_PROTOTYPE, active)?;
    Ok(channel_class)
}

/// `TracingChannel`: its `hasSubscribers` getter and trace methods.
fn tracing_class(c: &mut Context<'_>, api: RootId) -> Result<(), RootedError> {
    let tracing_class = class(
        c,
        "TracingChannel",
        crate::host::shared_vm::operation!("diagnosticsTracingConstructor"),
        1.0,
    )?;
    let tracing_prototype = get(c, tracing_class, "prototype")?;
    let undefined = c.undefined();
    install_members(
        c,
        tracing_prototype,
        &TRACING_MEMBERS,
        Attrs::HIDDEN,
        &[undefined],
    )?;
    put(c, api, api::TRACING_CLASS, tracing_class)
}

fn define_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    install_members(c, module, &FUNCTIONS, Attrs::ENUMERABLE, &[])
}

pub(crate) fn inert_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "ActiveChannel", None)?;
    Ok(c.undefined())
}
