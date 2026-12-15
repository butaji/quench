//! Validation and recording of a `timers/promises` call's `options` (`signal`, `ref`).
use super::*;
use crate::modules::js::is_undefined;

/// A `setTimeout` promise's delay is a Number or `undefined`.
pub(super) fn require_timeout_delay(
    context: &mut NativeContext<'_>,
    operation: RootId,
) -> Result<(), RootedError> {
    let delay = get(context, operation, PROMISE_DELAY)?;
    if !is_undefined(context, delay)
        && !context
            .rooted_value(delay)
            .is_some_and(|value| value.as_number().is_some())
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, delay, "delay", "number",
        )?);
    }
    Ok(())
}

/// Validates the timer's `options`, then records its `signal` and `ref` on the operation.
/// Returns the signal, which is `undefined` when there is none.
pub(super) fn retain_promise_options(
    context: &mut NativeContext<'_>,
    operation: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    if !is_undefined(context, options) {
        check_timer_options(context, options)?;
    }
    let signal = optional_property(context, options, "signal")?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_SIGNAL),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[signal],
    )?;
    let referenced = refed_option(context, options)?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_REFED),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[referenced],
    )?;
    Ok(signal)
}

/// `options[name]`, or `undefined` when the timer has no options.
fn optional_property(
    context: &mut NativeContext<'_>,
    options: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    if is_undefined(context, options) {
        Ok(context.undefined())
    } else {
        get(context, options, name)
    }
}

/// The `ref` option as a boolean: references by default.
fn refed_option(context: &mut NativeContext<'_>, options: RootId) -> Result<RootId, RootedError> {
    let referenced = optional_property(context, options, "ref")?;
    let referenced = if is_undefined(context, referenced) {
        true
    } else {
        context.truthy_rooted(referenced)?
    };
    Ok(context.boolean(referenced))
}

/// Node's `options` argument: an object that is neither `null` nor an array, with a valid
/// `signal` and `ref`.
fn check_timer_options(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    if !context.is_object_rooted(options)?
        || context
            .rooted_value(options)
            .is_some_and(|value| value.is_null())
        || context.is_array_rooted(options)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, options, "options", "Object",
        )?);
    }
    check_abort_signal_option(context, options)?;
    check_ref_option(context, options)
}

fn check_abort_signal_option(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    let signal = get(context, options, "signal")?;
    if is_undefined(context, signal) {
        return Ok(());
    }
    let signal = get(context, options, "signal")?;
    let aborted = context.string_rooted("aborted");
    if !context.is_object_rooted(signal)?
        || context
            .rooted_value(signal)
            .is_some_and(|value| value.is_null())
        || !context.has_property_rooted(signal, aborted)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            signal,
            "options.signal",
            "AbortSignal",
        )?);
    }
    Ok(())
}

fn check_ref_option(context: &mut NativeContext<'_>, options: RootId) -> Result<(), RootedError> {
    let referenced = get(context, options, "ref")?;
    if is_undefined(context, referenced) {
        return Ok(());
    }
    let referenced = get(context, options, "ref")?;
    if context
        .rooted_value(referenced)
        .is_some_and(|value| value.as_bool().is_some())
    {
        return Ok(());
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        context,
        referenced,
        "options.ref",
        "boolean",
    )?)
}
