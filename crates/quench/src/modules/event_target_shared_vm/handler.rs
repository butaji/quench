//! Event handler attributes (`on…` properties): the holder that keeps a handler, the listener
//! that calls it, and the listener count that follows whether the handler is a function.
use super::registry::{add_host_listener, adjust_size};
use super::*;
use crate::host::shared_vm::operation;
use crate::modules::keys::HANDLER;

/// `defineEventHandler`'s getter: the handler `container[field]` keeps, or null.
pub(in crate::modules) fn event_handler(
    c: &mut Context<'_>,
    container: RootId,
    field: &str,
) -> Result<RootId, RootedError> {
    let holder = get(c, container, field)?;
    let handler = if is_undefined(c, holder) {
        holder
    } else {
        get(c, holder, HANDLER)?
    };
    Ok(if is_nullish(c, handler) {
        c.null()
    } else {
        handler
    })
}

/// `defineEventHandler`'s setter for `kind` on `target`, its holder kept in
/// `container[field]`: the first assignment registers a wrapper listener that calls the
/// current handler; a later one keeps the wrapper's position, and the listener count follows
/// whether the handler is a function.
pub(in crate::modules) fn set_event_handler(
    c: &mut Context<'_>,
    target: RootId,
    container: RootId,
    field: &str,
    kind: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let holder = get(c, container, field)?;
    if is_undefined(c, holder) {
        let holder = c.null_object_rooted()?;
        put(c, holder, HANDLER, value)?;
        put(c, container, field, holder)?;
        let wrapper = c.host_function_named_with_data(
            operation!("eventHandlerInvoke"),
            "eventHandler",
            holder,
        )?;
        return add_host_listener(c, target, kind, wrapper, false, false);
    }
    let previous = get(c, holder, HANDLER)?;
    if c.is_callable_rooted(previous)? {
        adjust_size(c, target, kind, -1.0)?;
    }
    put(c, holder, HANDLER, value)?;
    if c.is_callable_rooted(value)? {
        adjust_size(c, target, kind, 1.0)?;
    }
    Ok(())
}

/// The event handler attribute's listener: calls the current handler, if a function.
pub(crate) fn event_handler_invoke(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let holder = c.host_function_data()?;
    let handler = get(c, holder, HANDLER)?;
    if !c.is_callable_rooted(handler)? {
        return Ok(c.undefined());
    }
    c.call_rooted(handler, receiver, args)
}
