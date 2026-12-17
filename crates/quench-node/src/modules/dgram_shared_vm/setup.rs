//! The `dgram` prototype and module objects: the handle-method table, `build` and the exports.

use super::*;
use crate::host::shared_vm::{marked_operation, operation};
use crate::modules::event_target_shared_vm::{
    install_members, plain_method_keyed, Attrs, FunctionName, Key,
};

const PROTOTYPE_METHODS: [(&str, crate::host::shared_vm::MarkedOperation); 26] = [
    ("bind", marked_operation!("dgramBind")),
    ("connect", marked_operation!("dgramConnect")),
    ("disconnect", marked_operation!("dgramDisconnect")),
    ("send", marked_operation!("dgramSend")),
    ("sendto", marked_operation!("dgramSendTo")),
    ("close", marked_operation!("dgramClose")),
    ("address", marked_operation!("dgramAddress")),
    ("remoteAddress", marked_operation!("dgramRemoteAddress")),
    ("setBroadcast", marked_operation!("dgramSetBroadcast")),
    ("setTTL", marked_operation!("dgramSetTtl")),
    ("setMulticastTTL", marked_operation!("dgramSetMulticastTtl")),
    (
        "setMulticastLoopback",
        marked_operation!("dgramSetMulticastLoopback"),
    ),
    (
        "setMulticastInterface",
        marked_operation!("dgramSetMulticastInterface"),
    ),
    ("addMembership", marked_operation!("dgramAddMembership")),
    ("dropMembership", marked_operation!("dgramDropMembership")),
    (
        "addSourceSpecificMembership",
        marked_operation!("dgramAddSourceMembership"),
    ),
    (
        "dropSourceSpecificMembership",
        marked_operation!("dgramDropSourceMembership"),
    ),
    ("ref", marked_operation!("dgramRef")),
    ("unref", marked_operation!("dgramUnref")),
    (
        "setRecvBufferSize",
        marked_operation!("dgramSetRecvBufferSize"),
    ),
    (
        "setSendBufferSize",
        marked_operation!("dgramSetSendBufferSize"),
    ),
    (
        "getRecvBufferSize",
        marked_operation!("dgramGetRecvBufferSize"),
    ),
    (
        "getSendBufferSize",
        marked_operation!("dgramGetSendBufferSize"),
    ),
    (
        "getSendQueueSize",
        marked_operation!("dgramGetSendQueueSize"),
    ),
    (
        "getSendQueueCount",
        marked_operation!("dgramGetSendQueueCount"),
    ),
    ("_healthCheck", marked_operation!("dgramHealthCheck")),
];

pub(super) fn build(c: &mut Context<'_>) -> Outcome {
    let holder = c.null_object_rooted()?;
    let slot = c.private_symbol_rooted(Some("state symbol"));
    put(c, holder, "stateSlot", slot)?;
    let symbols = crate::modules::util_shared_vm::symbols_binding(c)?;
    let owner = get(c, symbols, "owner_symbol")?;
    put(c, holder, "owner", owner)?;
    let binding = crate::modules::udp_binding::binding(c)?;
    put(c, holder, "binding", binding)?;
    let emitter_api = node_state(c)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventEmitter configuration missing"))?;
    let emitter = get(c, emitter_api, "emitterCtor")?;
    let socket =
        c.host_constructor_named_with_data(operation!("dgramSocketConstruct"), "Socket", emitter)?;
    let prototype = get(c, socket, "prototype")?;
    let emitter_prototype = get(c, emitter, "prototype")?;
    c.set_prototype_rooted(prototype, emitter_prototype)?;
    c.set_prototype_rooted(socket, emitter)?;
    methods(c, prototype, &PROTOTYPE_METHODS)?;
    let key = crate::modules::fs_shared_vm::classes::well_known_symbol(
        c,
        "asyncDispose",
        "nodejs.asyncDispose",
    )?;
    let dispose = plain_method_keyed(
        Key::Rooted(key),
        marked_operation!("dgramAsyncDispose"),
        FunctionName::Exact("[Symbol.asyncDispose]"),
    );
    install_members(c, prototype, &[dispose], Attrs::HIDDEN, &[])?;
    put(c, holder, "Socket", socket)?;
    Ok(holder)
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    let create = c.host_function_named(operation!("dgramCreateSocket"), "createSocket")?;
    put(c, module, "createSocket", create)?;
    let socket = intrinsics(c)?.socket;
    put(c, module, "Socket", socket)?;
    Ok(module)
}

/// `internal/dgram`: the key a socket's state is held under (`kStateSymbol`).
pub(crate) fn internal_module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    let slot = intrinsics(c)?.state_slot;
    put(c, module, "kStateSymbol", slot)?;
    Ok(module)
}
