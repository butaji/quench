//! `node:domain` error routing: a domain's `_errorHandler`, the uncaught-exception capture
//! callback, and the `process` listeners that keep the domain stack's clearer first.
use super::*;

/// Emits `error` as an `'error'` event on `domain`; whether a listener took it.
fn emit_error(c: &mut Context<'_>, domain: RootId, error: RootId) -> Result<bool, RootedError> {
    let event = c.string_rooted(ERROR_EVENT);
    let emitted = call_method(c, domain, "emit", &[event, error])?;
    c.truthy_rooted(emitted)
}

/// Marks an object or function that a domain catches as the domain's, thrown.
fn mark_thrown_error(
    c: &mut Context<'_>,
    domain: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if c.is_object_rooted(error)? || c.is_callable_rooted(error)? {
        mark_error(c, error, domain, true)?;
    }
    Ok(())
}

/// Exits `domain` while it is the active domain.
fn exit_while_active(
    c: &mut Context<'_>,
    state: RootId,
    domain: RootId,
) -> Result<(), RootedError> {
    let exports = get(c, state, STATE_EXPORTS)?;
    loop {
        let active = get(c, exports, ACTIVE)?;
        if !c.strict_equal_rooted(active, domain)? {
            break;
        }
        call_method(c, domain, "exit", &[])?;
    }
    Ok(())
}

/// `domain`'s `'error'` with no domain left on the stack: the capture callback is cleared while
/// the listeners run, then reinstated.
fn emit_with_capture_cleared(
    c: &mut Context<'_>,
    state: RootId,
    domain: RootId,
    error: RootId,
) -> Result<bool, RootedError> {
    let event = c.string_rooted(ERROR_EVENT);
    let count = call_method(c, domain, "listenerCount", &[event])?;
    if c.to_number(count)? > 0.0 {
        let set_capture = get(c, state, STATE_SET_CAPTURE)?;
        let process = process(c)?;
        let null = c.null();
        c.call_rooted(set_capture, process, &[null])?;
        let emitted = emit_error(c, domain, error);
        update_capture(c, state)?;
        return emitted;
    }
    Ok(false)
}

/// A listener of `domain` threw: the domain beneath it handles the thrown value.
fn handle_listener_throw(
    c: &mut Context<'_>,
    state: RootId,
    failure: RootedError,
) -> Result<bool, RootedError> {
    let Some(thrown) = failure.exception else {
        return Err(failure);
    };
    update_capture(c, state)?;
    let Some(&top) = stack(c, state)?.last() else {
        return Err(c.throw(thrown));
    };
    set_active(c, state, top)?;
    let handler = get(c, top, "_errorHandler")?;
    let result = c.call_rooted(handler, top, &[thrown])?;
    c.truthy_rooted(result)
}

/// `domain`'s `'error'` while domains remain on the stack: a listener's throw goes to the
/// domain beneath it.
fn emit_through_stack(
    c: &mut Context<'_>,
    state: RootId,
    domain: RootId,
    error: RootId,
) -> Result<bool, RootedError> {
    match emit_error(c, domain, error) {
        Ok(emitted) => Ok(emitted),
        Err(failure) => handle_listener_throw(c, state, failure),
    }
}

/// `domain._errorHandler(er)`, which the capture callback calls for an uncaught error:
/// whether a listener caught it.
fn error_handler(
    c: &mut Context<'_>,
    state: RootId,
    domain: RootId,
    error: RootId,
) -> Result<bool, RootedError> {
    mark_thrown_error(c, domain, error)?;
    exit_while_active(c, state, domain)?;
    let caught = if stack(c, state)?.is_empty() {
        emit_with_capture_cleared(c, state, domain, error)?
    } else {
        emit_through_stack(c, state, domain, error)?
    };
    clear(c, state)?;
    Ok(caught)
}

pub(crate) fn error_handler_method(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let error = arg(c, args, 0);
    let caught = error_handler(c, state, this, error)?;
    Ok(c.boolean(caught))
}

/// The uncaught-exception capture callback: `process.domain._errorHandler(er)`.
pub(crate) fn capture(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = process(c)?;
    let domain = get(c, process, DOMAIN)?;
    let error = arg(c, args, 0);
    call_method(c, domain, "_errorHandler", &[error])
}

pub(crate) fn clear_operation(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    clear(c, state)?;
    Ok(c.undefined())
}

pub(crate) fn update_capture_operation(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    update_capture(c, state)?;
    Ok(c.undefined())
}

/// `process`'s `'newListener'` listener: the domain stack's clearer stays the first
/// `'uncaughtException'` listener.
pub(crate) fn process_new_listener(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let clearer = get(c, state, STATE_CLEAR)?;
    let (name, listener) = (arg(c, args, 0), arg(c, args, 1));
    if c.string_text(name)?.as_deref() == Some(UNCAUGHT_EXCEPTION)
        && !c.strict_equal_rooted(listener, clearer)?
    {
        let process = process(c)?;
        call_method(c, process, "removeListener", &[name, clearer])?;
        call_method(c, process, "prependListener", &[name, clearer])?;
    }
    Ok(c.undefined())
}

/// `process`'s `'removeListener'` listener: the clearer goes with the last other
/// `'uncaughtException'` listener.
pub(crate) fn process_remove_listener(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let clearer = get(c, state, STATE_CLEAR)?;
    let (name, listener) = (arg(c, args, 0), arg(c, args, 1));
    if c.string_text(name)?.as_deref() == Some(UNCAUGHT_EXCEPTION)
        && !c.strict_equal_rooted(listener, clearer)?
    {
        let process = process(c)?;
        let listeners = call_method(c, process, "listeners", &[name])?;
        let listeners = c.array_like_values_rooted(listeners)?;
        if let [only] = listeners[..] {
            if c.strict_equal_rooted(only, clearer)? {
                call_method(c, process, "removeListener", &[name, clearer])?;
            }
        }
    }
    Ok(c.undefined())
}

/// `process.setUncaughtExceptionCaptureCallback` while domains own the capture callback.
pub(crate) fn refuse_capture(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let error = c.error_rooted(
        "The `domain` module is in use, which is mutually exclusive with calling process.setUncaughtExceptionCaptureCallback()",
    )?;
    crate::modules::node_errors_shared_vm::decorate_error(
        c,
        error,
        crate::modules::codes::DOMAIN_CANNOT_SET_UNCAUGHT_EXCEPTION_CAPTURE,
    )?;
    let stack = get(c, error, "stack")?;
    let stack = c.to_string(stack)?;
    let require_stack = get(c, state, STATE_REQUIRE_STACK)?;
    let require_stack = c.to_string(require_stack)?;
    let stack = c.string_rooted(&format!(
        "{stack}\n{}\n{require_stack}",
        "-".repeat(STACK_RULE_WIDTH)
    ));
    put(c, error, "stack", stack)?;
    Err(c.throw(error))
}
