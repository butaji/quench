//! Dispatch: `dispatchEvent` and the walk of a listener list that delivers a DOM event
//! (`dispatch`) or a NodeEventTarget value (`hybrid_dispatch`). A listener's failure is
//! reported on the next tick.
use super::registry::{list_root, remove_record};
use super::target::is_event_target;
use super::*;

/// `dispatchEvent(event)`.
pub(crate) fn dispatch_event(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if !is_event_target(c, receiver)? {
        return Err(invalid_this_of(c, "EventTarget"));
    }
    if args.is_empty() {
        return Err(missing_args(c, &["event"]));
    }
    let event = args[0];
    let Some(state) = slot(c, event, EVENT_SLOT)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, event, "event", "Event",
        )?);
    };
    if flag(c, state, field::DISPATCHING)? {
        let kind = get(c, state, field::TYPE)?;
        let kind = c.to_string(kind)?;
        let error = c.error_rooted(&format!("The event \"{kind}\" is already being dispatched"))?;
        crate::modules::node_errors_shared_vm::decorate_error(
            c,
            error,
            crate::modules::codes::EVENT_RECURSION,
        )?;
        return Err(c.throw(error));
    }
    dispatch(c, receiver, event, state)?;
    let prevented = flag(c, state, field::PREVENTED)?;
    Ok(c.boolean(!prevented))
}

/// `kHybridDispatch` for a DOM event: walks the type's list, removing `once` records before
/// their call. A listener's throw, or its returned promise's rejection, is reported as an
/// uncaught exception on the next tick. After the first call the event is no longer
/// "being dispatched", as Node clears the flag per listener.
pub(in crate::modules) fn dispatch(
    c: &mut Context<'_>,
    target: RootId,
    event: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    put(c, state, field::TARGET, target)?;
    put_flag(c, state, field::DISPATCHING, true)?;
    let table = receiver_slot(c, target, TARGET_SLOT, "EventTarget")?;
    let kind = get(c, state, field::TYPE)?;
    if let Some(root) = list_root(c, table, kind)? {
        walk_listeners(c, target, event, state, table, kind, root)?;
    }
    put_flag(c, state, field::DISPATCHING, false)
}

/// Calls the records of `root`'s list from its first one, in order: a record is skipped when
/// removed, or when the event stopped propagation and it does not resist; a `once` record
/// leaves the list before its call.
fn walk_listeners(
    c: &mut Context<'_>,
    target: RootId,
    event: RootId,
    state: RootId,
    table: RootId,
    kind: RootId,
    root: RootId,
) -> Result<(), RootedError> {
    let root_resists = flag(c, root, record::RESIST)?;
    let mut handler = get(c, root, record::NEXT)?;
    while !is_undefined(c, handler) {
        let stopped = flag(c, state, field::STOPPED)?;
        if !(root_resists || flag(c, handler, record::PASSIVE)? || !stopped) {
            break;
        }
        let next = get(c, handler, record::NEXT)?;
        if flag(c, handler, record::REMOVED)? || (stopped && !flag(c, handler, record::RESIST)?) {
            handler = next;
            continue;
        }
        if flag(c, handler, record::ONCE)? {
            remove_record(c, target, table, kind, root, handler)?;
        }
        let listener = get(c, handler, record::LISTENER)?;
        let passive = flag(c, handler, record::PASSIVE)?;
        put_flag(c, state, field::PASSIVE, passive)?;
        let delivery = invoke(c, target, listener, event);
        put_flag(c, state, field::PASSIVE, false)?;
        put_flag(c, state, field::DISPATCHING, false)?;
        report_delivery(c, delivery)?;
        handler = next;
    }
    Ok(())
}

/// A function listener is called with the target as `this`; an object's `handleEvent`, when
/// truthy, with the object.
fn invoke(
    c: &mut Context<'_>,
    target: RootId,
    listener: RootId,
    event: RootId,
) -> Result<RootId, RootedError> {
    if c.is_callable_rooted(listener)? {
        return c.call_rooted(listener, target, &[event]);
    }
    let handle = get(c, listener, "handleEvent")?;
    if !c.truthy_rooted(handle)? {
        return Ok(c.undefined());
    }
    c.call_rooted(handle, listener, &[event])
}

/// Reports one listener's outcome: a thrown exception goes to the next tick and a thenable
/// result's rejection with it; any other error propagates.
fn report_delivery(
    c: &mut Context<'_>,
    delivery: Result<RootId, RootedError>,
) -> Result<(), RootedError> {
    match delivery {
        Ok(result) => report_rejection(c, result),
        Err(error) => {
            let Some(reason) = error.exception else {
                return Err(error);
            };
            queue_uncaught(c, reason)
        }
    }
}

/// Node's `addCatch`: a thenable result's rejection becomes an uncaught exception.
fn report_rejection(c: &mut Context<'_>, result: RootId) -> Result<(), RootedError> {
    if is_nullish(c, result) || !is_object_like(c, result)? {
        return Ok(());
    }
    let then = get(c, result, "then")?;
    if c.is_callable_rooted(then)? {
        let report =
            c.host_function(crate::host::shared_vm::operation!("eventTargetQueueError"))?;
        let undefined = c.undefined();
        c.call_rooted(then, result, &[undefined, report])?;
    }
    Ok(())
}

/// `process.nextTick(() => { throw reason; })`: `reason` reaches the uncaught-exception path.
pub(in crate::modules) fn queue_uncaught(
    c: &mut Context<'_>,
    reason: RootId,
) -> Result<(), RootedError> {
    let callback = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("eventTargetRethrow"),
        "",
        reason,
    )?;
    let undefined = c.undefined();
    crate::modules::shared_event_loop::queue_next_tick(c, callback, undefined, &[])
}

/// `emitUncaughtException(error)`: throws `error` on the next tick.
pub(crate) fn queue_listener_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let reason = arg(c, args, 0);
    queue_uncaught(c, reason)?;
    Ok(c.undefined())
}

pub(crate) fn rethrow_listener_error(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let reason = c.host_function_data()?;
    Err(c.throw(reason))
}

/// `kHybridDispatch(nodeValue, type, event)`: walks `kind`'s listeners as `dispatch` does;
/// Node-style ones receive `node_value`, DOM ones the event, which `make_event` makes on
/// first need when none is given.
pub(crate) fn hybrid_dispatch(
    c: &mut Context<'_>,
    target: RootId,
    node_value: RootId,
    kind: RootId,
    event: Option<RootId>,
    make_event: &dyn Fn(&mut Context<'_>) -> Result<RootId, RootedError>,
) -> Result<(), RootedError> {
    let table = receiver_slot(c, target, TARGET_SLOT, "EventTarget")?;
    let Some(root) = list_root(c, table, kind)? else {
        return Ok(());
    };
    let mut event = event
        .map(|event| begin_dispatch(c, target, event))
        .transpose()?;
    let mut handler = get(c, root, record::NEXT)?;
    while !is_undefined(c, handler) {
        let next = get(c, handler, record::NEXT)?;
        let stopped = event_stopped(c, event)?;
        if flag(c, handler, record::REMOVED)? || (stopped && !flag(c, handler, record::RESIST)?) {
            handler = next;
            continue;
        }
        if flag(c, handler, record::ONCE)? {
            remove_record(c, target, table, kind, root, handler)?;
        }
        let argument = hybrid_argument(c, target, node_value, handler, &mut event, make_event)?;
        let listener = get(c, handler, record::LISTENER)?;
        let delivery = invoke(c, target, listener, argument);
        report_delivery(c, delivery)?;
        handler = next;
    }
    if let Some((_, state)) = event {
        put_flag(c, state, field::DISPATCHING, false)?;
    }
    Ok(())
}

/// Whether the dispatching event has stopped propagation; a value without an event has not.
fn event_stopped(
    c: &mut Context<'_>,
    event: Option<(RootId, RootId)>,
) -> Result<bool, RootedError> {
    match event {
        Some((_, state)) => flag(c, state, field::STOPPED),
        None => Ok(false),
    }
}

/// The argument of a hybrid listener: the Node value for a Node-style listener, else the DOM
/// event, which `make_event` makes (and begins dispatching) on first need.
fn hybrid_argument(
    c: &mut Context<'_>,
    target: RootId,
    node_value: RootId,
    handler: RootId,
    event: &mut Option<(RootId, RootId)>,
    make_event: &dyn Fn(&mut Context<'_>) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    if flag(c, handler, record::NODE_STYLE)? {
        return Ok(node_value);
    }
    if let Some((made, _)) = *event {
        return Ok(made);
    }
    let made = make_event(c)?;
    *event = Some(begin_dispatch(c, target, made)?);
    Ok(made)
}

/// An event entering dispatch at `target`: `(event, its state)`.
fn begin_dispatch(
    c: &mut Context<'_>,
    target: RootId,
    event: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let state = receiver_slot(c, event, EVENT_SLOT, "Event")?;
    put(c, state, field::TARGET, target)?;
    put_flag(c, state, field::DISPATCHING, true)?;
    Ok((event, state))
}
