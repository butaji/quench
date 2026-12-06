//! Closing: `close`, the abort signal, `asyncDispose` and the health check.

use super::*;

pub(crate) fn close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = state(c, this)?;
    let callback = arg(c, args, 0);
    if c.is_callable_rooted(callback)? {
        let event = c.string_rooted("close");
        call_method(c, this, "on", &[event, callback])?;
    }
    let queue = get(c, state, "queue")?;
    if !is_undefined(c, queue) {
        let pending = closure(
            c,
            crate::host::shared_vm::operation!("dgramQueuedClose"),
            &[this],
        )?;
        call_method(c, queue, "push", &[pending])?;
        return Ok(this);
    }
    let handle = running_handle(c, this)?;
    if truthy(c, state, "receiving")? {
        call_method(c, handle, "recvStop", &[])?;
        let no = c.boolean(false);
        put(c, state, "receiving", no)?;
    }
    call_method(c, handle, "close", &[])?;
    let null = c.null();
    put(c, state, "handle", null)?;
    let event = c.string_rooted("close");
    let announce = closure(
        c,
        crate::host::shared_vm::operation!("dgramEmitEvent"),
        &[this, event],
    )?;
    next_tick(c, announce, &[])?;
    Ok(this)
}

pub(crate) fn queued_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket] = captures(c)?;
    call_method(c, socket, "close", &[])
}

pub(crate) fn close_on_abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket] = captures(c)?;
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    if !is_nullish(c, handle) {
        call_method(c, socket, "close", &[])?;
    }
    Ok(c.undefined())
}

/// `[Symbol.asyncDispose]()`: close the socket unless it is closed already.
pub(crate) fn async_dispose(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state(c, this)?;
    let handle = handle(c, state)?;
    if is_nullish(c, handle) {
        return crate::modules::util_module_shared_vm::disposed_promise(c);
    }
    crate::modules::util_module_shared_vm::close_promise(c, this)
}

pub(crate) fn health_check(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    running_handle(c, this)?;
    Ok(c.undefined())
}

fn truthy(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.truthy_rooted(value)
}
