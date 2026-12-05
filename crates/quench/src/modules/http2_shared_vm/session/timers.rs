//! The session's timeout: `setTimeout`, the timer the session's traffic refreshes, and its firing.

use super::*;

/// `session[kUpdateTimer]()`.
pub(in super::super) fn update_timer(
    c: &mut Context<'_>,
    target: RootId,
) -> Result<(), RootedError> {
    let timer = get_slot(c, target, Slot::Timeout)?;
    if c.truthy_rooted(timer)? {
        call_method(c, timer, "refresh", &[])?;
    }
    Ok(())
}

/// `setStreamTimeout(msecs, callback)`, shared by sessions and streams.
pub(in super::super) fn set_timeout(
    c: &mut Context<'_>,
    this: RootId,
    msecs: RootId,
    callback: RootId,
) -> Outcome {
    if truthy_member(c, this, "destroyed")? {
        return Ok(this);
    }
    put(c, this, "timeout", msecs)?;
    let duration = validate_number(c, msecs, "msecs")?;
    let timer = get_slot(c, this, Slot::Timeout)?;
    if c.truthy_rooted(timer)? {
        let undefined = c.undefined();
        crate::modules::timers_shared_vm::clear_timer(c, undefined, &[timer])?;
    }
    let has_callback = !is_undefined(c, callback);
    if duration == 0.0 {
        disarm(c, this, callback, has_callback)?;
    } else {
        arm(c, this, duration, callback, has_callback)?;
    }
    Ok(this)
}

/// A zero timeout: the timer's slot is cleared, and so is the `timeout` listener.
fn disarm(
    c: &mut Context<'_>,
    this: RootId,
    callback: RootId,
    has_callback: bool,
) -> Result<(), RootedError> {
    let null = c.null();
    put_slot(c, this, Slot::Timeout, null)?;
    if has_callback {
        validate_function(c, callback, "callback")?;
        crate::modules::stream_shared_vm::remove_listener(c, this, "timeout", callback)?;
    }
    Ok(())
}

/// A positive timeout: an unreferenced timer that fires `_onTimeout`, and the `timeout` listener.
fn arm(
    c: &mut Context<'_>,
    this: RootId,
    duration: f64,
    callback: RootId,
    has_callback: bool,
) -> Result<(), RootedError> {
    let fired = closure(c, Member::TimerFired, &[this])?;
    let undefined = c.undefined();
    let delay = c.number(duration);
    let timer = crate::modules::timers_shared_vm::set_timeout(c, undefined, &[fired, delay])?;
    call_method(c, timer, "unref", &[])?;
    put_slot(c, this, Slot::Timeout, timer)?;
    let session = get_slot(c, this, Slot::Session)?;
    if c.is_object_rooted(session)? {
        update_timer(c, session)?;
    }
    if has_callback {
        validate_function(c, callback, "callback")?;
        once(c, this, "timeout", callback)?;
    }
    Ok(())
}

/// `session._onTimeout()`: the `timeout` event, unless the session is destroyed.
pub(super) fn on_timeout(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if !destroyed(c, this)? {
        emit(c, this, "timeout", &[])?;
    }
    Ok(())
}
