//! The `worker_threads` module's exports and the environment data a thread shares.

use super::worker_thread::*;
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `setEnvironmentData(key, value)`: undefined removes the key.
pub(crate) fn set_environment_data(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let map = member(c, member::ENVIRONMENT)?;
    let key = arg(c, args, 0);
    let value = arg(c, args, 1);
    if is_undefined(c, value) {
        call_method(c, map, "delete", &[key])?;
    } else {
        call_method(c, map, "set", &[key, value])?;
    }
    Ok(c.undefined())
}

pub(crate) fn get_environment_data(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let map = member(c, member::ENVIRONMENT)?;
    let key = arg(c, args, 0);
    call_method(c, map, "get", &[key])
}

/// A worker receives its parent's environment data as it was at the worker's creation.
pub(crate) fn adopt_environment(c: &mut Context<'_>, inherited: RootId) -> Result<(), RootedError> {
    let api = super::super::api(c)?;
    put(c, api, member::ENVIRONMENT, inherited)
}

pub(crate) fn move_message_port_to_context(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::METHOD_NOT_IMPLEMENTED,
        "The moveMessagePortToContext() method is not implemented",
    ))
}

/// `postMessageToThread`: Quench delivers no cross-thread messages outside ports.
pub(crate) fn post_message_to_thread(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let error = throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::WORKER_MESSAGING_FAILED,
        "Cannot find the destination thread or listener",
    );
    let promise = c.pending_promise_rooted()?;
    if let Some(reason) = error.exception {
        c.reject_promise_rooted(promise, reason)?;
        return Ok(promise);
    }
    Err(error)
}

/// The `worker_threads` exports, in Node's order.
pub(crate) fn module(c: &mut Context<'_>, facts: ThreadFacts) -> Result<RootId, RootedError> {
    let api = super::super::api(c)?;
    let module = c.object_rooted()?;
    put_thread_flags(c, api, module, &facts)?;
    put_message_exports(c, module)?;
    put_thread_identity(c, api, module, &facts)?;
    put(c, module, "parentPort", facts.parent_port)?;
    put(c, module, "workerData", facts.data)?;
    let broadcast = get(c, api, member::BROADCAST_CHANNEL)?;
    put(c, module, "BroadcastChannel", broadcast)?;
    module_function(
        c,
        module,
        "setEnvironmentData",
        crate::host::shared_vm::operation!("workerEnvironmentSet"),
    )?;
    module_function(
        c,
        module,
        "getEnvironmentData",
        crate::host::shared_vm::operation!("workerEnvironmentGet"),
    )?;
    Ok(module)
}

/// `isInternalThread`, `isMainThread`, and the `MessagePort` and `MessageChannel` classes.
pub(super) fn put_thread_flags(
    c: &mut Context<'_>,
    api: RootId,
    module: RootId,
    facts: &ThreadFacts,
) -> Result<(), RootedError> {
    let no = c.boolean(false);
    put(c, module, "isInternalThread", no)?;
    let is_main = c.boolean(facts.is_main);
    put(c, module, "isMainThread", is_main)?;
    for name in [member::MESSAGE_PORT, member::MESSAGE_CHANNEL] {
        let class = get(c, api, name)?;
        put(c, module, name, class)?;
    }
    Ok(())
}

/// The message-port helpers: the markers, port transfer and receipt, resource limits and
/// cross-thread posting.
pub(super) fn put_message_exports(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, op) in [
        ("markAsUncloneable", marked_operation!("markAsUncloneable")),
        (
            "markAsUntransferable",
            marked_operation!("markAsUntransferable"),
        ),
        (
            "isMarkedAsUntransferable",
            marked_operation!("isMarkedAsUntransferable"),
        ),
    ] {
        module_function(c, module, name, op.id())?;
    }
    module_function(
        c,
        module,
        "moveMessagePortToContext",
        crate::host::shared_vm::operation!("workerMoveMessagePortToContext"),
    )?;
    module_function(
        c,
        module,
        "receiveMessageOnPort",
        crate::host::shared_vm::operation!("messagingReceiveMessageOnPort"),
    )?;
    let limits = c.object_rooted()?;
    put(c, module, "resourceLimits", limits)?;
    module_function(
        c,
        module,
        "postMessageToThread",
        crate::host::shared_vm::operation!("workerPostMessageToThread"),
    )
}

/// `threadId`, `threadName`, `SHARE_ENV` and the `Worker` class.
pub(super) fn put_thread_identity(
    c: &mut Context<'_>,
    api: RootId,
    module: RootId,
    facts: &ThreadFacts,
) -> Result<(), RootedError> {
    let thread_id = c.number(facts.thread_id as f64);
    put(c, module, "threadId", thread_id)?;
    let name = c.string_rooted(if facts.is_main {
        MAIN_THREAD_NAME
    } else {
        WORKER_THREAD_NAME
    });
    put(c, module, "threadName", name)?;
    let shared = share_env(c)?;
    put(c, module, "SHARE_ENV", shared)?;
    let worker = get(c, api, member::WORKER)?;
    put(c, module, "Worker", worker)
}

/// Puts a host function of `op` on the module under `name`.
pub(super) fn module_function(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
    op: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let function = c.host_function_named(op, name)?;
    put(c, module, name, function)
}

/// The classes a global group installs (`MessagePort`, `MessageChannel`, `BroadcastChannel`).
pub(crate) fn global_class(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    let api = super::super::api(c)?;
    get(c, api, name)
}
