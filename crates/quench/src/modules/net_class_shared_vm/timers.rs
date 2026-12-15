//! The Socket's inactivity timeout: the timer it arms, its duration and `setTimeout`.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::is_nullish;

pub(crate) fn clear_timeout_timer(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let timer = get(c, socket, TIMEOUT_TIMER)?;
    if !c.rooted_value(timer).is_some_and(|value| value.is_null()) && !is_undefined(c, timer) {
        let global = c.global_root()?;
        call_method(c, global, "clearTimeout", &[timer])?;
    }
    let null = c.null();
    install_members(
        c,
        socket,
        &[Member::Data(
            Key::Name(TIMEOUT_TIMER),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[null],
    )
}

/// Restart the inactivity timer of a connected socket with a timeout.
pub(crate) fn socket_reset_timeout(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    clear_timeout_timer(c, this)?;
    let timeout = get(c, this, TIMEOUT)?;
    let active = c
        .rooted_value(timeout)
        .and_then(|value| value.as_number())
        .is_some_and(|ms| ms > 0.0);
    if active && !truthy(c, this, "destroyed")? && !truthy(c, this, "connecting")? {
        let fire = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("netSocketTimeoutFire"),
            "",
            this,
        )?;
        let global = c.global_root()?;
        let timer = call_method(c, global, "setTimeout", &[fire, timeout])?;
        invoke(c, "unrefTimeout", &[timer])?;
        install_members(
            c,
            this,
            &[Member::Data(
                Key::Name(TIMEOUT_TIMER),
                DataValue::Capture(0),
            )],
            Attrs::HIDDEN,
            &[timer],
        )?;
    }
    Ok(c.undefined())
}

pub(crate) fn socket_timeout_fire(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let socket = c.host_function_data()?;
    emit(c, socket, "timeout", &[])?;
    Ok(c.undefined())
}

pub(crate) fn socket_set_timeout(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (timeout, callback) = (arg(c, args, 0), arg(c, args, 1));
    let Some(milliseconds) = c.rooted_value(timeout).and_then(|value| value.as_number()) else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, timeout, "msecs", "number",
        )?);
    };
    if !milliseconds.is_finite() || milliseconds < 0.0 {
        let received = crate::modules::util_shared_vm::range_error_received(c, timeout)?;
        let error = c.range_error_rooted(&format!(
            "The value of \"msecs\" is out of range. It must be a non-negative finite number. Received {received}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_range_error(
            c,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        return Err(c.throw(error));
    }
    if !is_undefined(c, callback) {
        if !c.is_callable_rooted(callback)? {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                c, callback, "callback", "function",
            )?);
        }
        // `setStreamTimeout`: a zero timeout removes the callback instead of adding it.
        let event = c.string_rooted("timeout");
        let method = if milliseconds == 0.0 {
            "removeListener"
        } else {
            "once"
        };
        call_method(c, this, method, &[event, callback])?;
    }
    set(c, this, "timeout", timeout)?;
    install_members(
        c,
        this,
        &[Member::Data(Key::Name(TIMEOUT), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[timeout],
    )?;
    socket_reset_timeout(c, this, &[])?;
    Ok(this)
}

pub(crate) fn socket_unref_timer(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let mut socket = this;
    while !is_nullish(c, socket) {
        let timer = get(c, socket, TIMEOUT_TIMER)?;
        if !is_nullish(c, timer) {
            call_method(c, timer, "refresh", &[])?;
        }
        socket = get(c, socket, "_parent")?;
    }
    Ok(c.undefined())
}
