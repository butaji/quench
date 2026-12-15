//! The channel classes and the module object: the method tables, the prototypes, the exports and the module's own intrinsics.

use super::*;

/// A class member: (name, operation, length).
type Method = (&'static str, MarkedOperation, f64);

/// `Channel.prototype` and `ActiveChannel.prototype` share one operation per member (each
/// state is the other with nothing subscribed or bound), with Node's per-class lengths.
const CHANNEL_METHODS: [Method; 6] = [
    (
        "subscribe",
        marked_operation!("diagnosticsChannelSubscribe"),
        1.0,
    ),
    (
        "unsubscribe",
        marked_operation!("diagnosticsChannelUnsubscribe"),
        0.0,
    ),
    (
        "bindStore",
        marked_operation!("diagnosticsChannelBindStore"),
        2.0,
    ),
    (
        "unbindStore",
        marked_operation!("diagnosticsChannelUnbindStore"),
        0.0,
    ),
    (
        "publish",
        marked_operation!("diagnosticsChannelPublish"),
        0.0,
    ),
    (
        "runStores",
        marked_operation!("diagnosticsChannelRunStores"),
        3.0,
    ),
];

const ACTIVE_CHANNEL_METHODS: [Method; 6] = [
    (
        "subscribe",
        marked_operation!("diagnosticsChannelSubscribe"),
        1.0,
    ),
    (
        "unsubscribe",
        marked_operation!("diagnosticsChannelUnsubscribe"),
        1.0,
    ),
    (
        "bindStore",
        marked_operation!("diagnosticsChannelBindStore"),
        2.0,
    ),
    (
        "unbindStore",
        marked_operation!("diagnosticsChannelUnbindStore"),
        1.0,
    ),
    (
        "publish",
        marked_operation!("diagnosticsChannelPublish"),
        1.0,
    ),
    (
        "runStores",
        marked_operation!("diagnosticsChannelRunStores"),
        3.0,
    ),
];

/// The members before `hasSubscribers` in each channel prototype's key order.
const MEMBERS_BEFORE_HAS_SUBSCRIBERS: usize = 4;

const TRACING_METHODS: [Method; 5] = [
    (
        "subscribe",
        marked_operation!("diagnosticsTracingSubscribe"),
        1.0,
    ),
    (
        "unsubscribe",
        marked_operation!("diagnosticsTracingUnsubscribe"),
        1.0,
    ),
    ("traceSync", marked_operation!("diagnosticsTraceSync"), 1.0),
    (
        "tracePromise",
        marked_operation!("diagnosticsTracePromise"),
        1.0,
    ),
    (
        "traceCallback",
        marked_operation!("diagnosticsTraceCallback"),
        1.0,
    ),
];

/// The module's functions after `channel`, in Node's export order.
const FUNCTIONS: [Method; 5] = [
    ("channel", marked_operation!("diagnosticsChannel"), 1.0),
    (
        "hasSubscribers",
        marked_operation!("diagnosticsHasSubscribers"),
        1.0,
    ),
    ("subscribe", marked_operation!("diagnosticsSubscribe"), 2.0),
    (
        "tracingChannel",
        marked_operation!("diagnosticsTracingChannel"),
        1.0,
    ),
    (
        "unsubscribe",
        marked_operation!("diagnosticsUnsubscribe"),
        2.0,
    ),
];

fn define_methods(
    c: &mut Context<'_>,
    holder: RootId,
    methods: &[Method],
) -> Result<(), RootedError> {
    for &(name, op, length) in methods {
        let function = c.host_function_named(op.id(), name)?;
        let length = c.number(length);
        c.define_named_data_property_rooted(function, "length", length, false, false, true)?;
        c.define_named_data_property_rooted(holder, name, function, true, false, true)?;
    }
    Ok(())
}

fn define_getter(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    op: quench_runtime::HostFunctionId,
    data: RootId,
) -> Result<(), RootedError> {
    let getter = c.host_function_named_with_data(op, &format!("get {name}"), data)?;
    let key = c.string_rooted(name);
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(false),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(holder, key, fields)?;
    Ok(())
}

/// A class as a declaration makes it: its prototype's methods non-enumerable, `prototype`
/// read-only.
fn class(
    c: &mut Context<'_>,
    name: &str,
    constructor: quench_runtime::HostFunctionId,
    length: f64,
) -> Outcome {
    let class = c.host_constructor_named(constructor, name)?;
    let length = c.number(length);
    c.define_named_data_property_rooted(class, "length", length, false, false, true)?;
    let prototype = get(c, class, "prototype")?;
    c.define_named_data_property_rooted(class, "prototype", prototype, false, false, false)?;
    Ok(class)
}

/// A channel prototype: Node's members, `hasSubscribers` answering `active`.
fn channel_prototype(
    c: &mut Context<'_>,
    class: RootId,
    methods: &[Method],
    active: bool,
) -> Outcome {
    let prototype = get(c, class, "prototype")?;
    let (before, after) = methods.split_at(MEMBERS_BEFORE_HAS_SUBSCRIBERS);
    define_methods(c, prototype, before)?;
    let active = c.boolean(active);
    define_getter(
        c,
        prototype,
        "hasSubscribers",
        crate::host::shared_vm::operation!("diagnosticsChannelHasSubscribers"),
        active,
    )?;
    define_methods(c, prototype, after)?;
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
    let channel_class = channel_classes(c, api, global)?;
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
fn channel_classes(
    c: &mut Context<'_>,
    api: RootId,
    global: RootId,
) -> Result<RootId, RootedError> {
    let channel_class = class(
        c,
        "Channel",
        crate::host::shared_vm::operation!("diagnosticsChannelConstructor"),
        1.0,
    )?;
    let prototype = channel_prototype(c, channel_class, &CHANNEL_METHODS, false)?;
    put(c, api, api::CHANNEL_PROTOTYPE, prototype)?;
    put(c, api, api::CHANNEL_CLASS, channel_class)?;
    let symbol = intrinsic(c, global, "Symbol")?;
    let has_instance = intrinsic(c, symbol, "hasInstance")?;
    let is_channel = c.host_function_named(
        crate::host::shared_vm::operation!("diagnosticsChannelHasInstance"),
        "[Symbol.hasInstance]",
    )?;
    c.define_data_property_rooted(channel_class, has_instance, is_channel, true, false, true)?;
    let active_class = class(
        c,
        "ActiveChannel",
        crate::host::shared_vm::operation!("diagnosticsInertConstructor"),
        0.0,
    )?;
    let active = channel_prototype(c, active_class, &ACTIVE_CHANNEL_METHODS, true)?;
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
    define_getter(
        c,
        tracing_prototype,
        "hasSubscribers",
        crate::host::shared_vm::operation!("diagnosticsTracingHasSubscribers"),
        undefined,
    )?;
    define_methods(c, tracing_prototype, &TRACING_METHODS)?;
    put(c, api, api::TRACING_CLASS, tracing_class)
}

fn define_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for &(name, op, length) in &FUNCTIONS {
        let function = c.host_function_named(op.id(), name)?;
        let length = c.number(length);
        c.define_named_data_property_rooted(function, "length", length, false, false, true)?;
        put(c, module, name, function)?;
    }
    Ok(())
}

pub(crate) fn inert_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "ActiveChannel", None)?;
    Ok(c.undefined())
}
