//! The `dgram` prototype and module objects: the handle-method table, `build` and the exports.

use super::*;
use crate::modules::event_target_shared_vm::{Attrs, FunctionName, Key, Member, Method, MethodData, install_members};

const PROTOTYPE_METHODS: [(&str, crate::host::shared_vm::MarkedOperation); 26] = [
    (
        "bind",
        crate::host::shared_vm::marked_operation!("dgramBind"),
    ),
    (
        "connect",
        crate::host::shared_vm::marked_operation!("dgramConnect"),
    ),
    (
        "disconnect",
        crate::host::shared_vm::marked_operation!("dgramDisconnect"),
    ),
    (
        "send",
        crate::host::shared_vm::marked_operation!("dgramSend"),
    ),
    (
        "sendto",
        crate::host::shared_vm::marked_operation!("dgramSendTo"),
    ),
    (
        "close",
        crate::host::shared_vm::marked_operation!("dgramClose"),
    ),
    (
        "address",
        crate::host::shared_vm::marked_operation!("dgramAddress"),
    ),
    (
        "remoteAddress",
        crate::host::shared_vm::marked_operation!("dgramRemoteAddress"),
    ),
    (
        "setBroadcast",
        crate::host::shared_vm::marked_operation!("dgramSetBroadcast"),
    ),
    (
        "setTTL",
        crate::host::shared_vm::marked_operation!("dgramSetTtl"),
    ),
    (
        "setMulticastTTL",
        crate::host::shared_vm::marked_operation!("dgramSetMulticastTtl"),
    ),
    (
        "setMulticastLoopback",
        crate::host::shared_vm::marked_operation!("dgramSetMulticastLoopback"),
    ),
    (
        "setMulticastInterface",
        crate::host::shared_vm::marked_operation!("dgramSetMulticastInterface"),
    ),
    (
        "addMembership",
        crate::host::shared_vm::marked_operation!("dgramAddMembership"),
    ),
    (
        "dropMembership",
        crate::host::shared_vm::marked_operation!("dgramDropMembership"),
    ),
    (
        "addSourceSpecificMembership",
        crate::host::shared_vm::marked_operation!("dgramAddSourceMembership"),
    ),
    (
        "dropSourceSpecificMembership",
        crate::host::shared_vm::marked_operation!("dgramDropSourceMembership"),
    ),
    ("ref", crate::host::shared_vm::marked_operation!("dgramRef")),
    (
        "unref",
        crate::host::shared_vm::marked_operation!("dgramUnref"),
    ),
    (
        "setRecvBufferSize",
        crate::host::shared_vm::marked_operation!("dgramSetRecvBufferSize"),
    ),
    (
        "setSendBufferSize",
        crate::host::shared_vm::marked_operation!("dgramSetSendBufferSize"),
    ),
    (
        "getRecvBufferSize",
        crate::host::shared_vm::marked_operation!("dgramGetRecvBufferSize"),
    ),
    (
        "getSendBufferSize",
        crate::host::shared_vm::marked_operation!("dgramGetSendBufferSize"),
    ),
    (
        "getSendQueueSize",
        crate::host::shared_vm::marked_operation!("dgramGetSendQueueSize"),
    ),
    (
        "getSendQueueCount",
        crate::host::shared_vm::marked_operation!("dgramGetSendQueueCount"),
    ),
    (
        "_healthCheck",
        crate::host::shared_vm::marked_operation!("dgramHealthCheck"),
    ),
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
    let socket = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("dgramSocketConstruct"),
        "Socket",
        emitter,
    )?;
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
    let dispose = Member::Method(
        Method::keyed(
            Key::Rooted(key),
            crate::host::shared_vm::marked_operation!("dgramAsyncDispose"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("[Symbol.asyncDispose]")),
    );
    install_members(c, prototype, &[dispose], Attrs::HIDDEN, &[])?;
    put(c, holder, "Socket", socket)?;
    Ok(holder)
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    let create = c.host_function_named(
        crate::host::shared_vm::operation!("dgramCreateSocket"),
        "createSocket",
    )?;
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
