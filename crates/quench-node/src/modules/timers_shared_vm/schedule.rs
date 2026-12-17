//! Timeout scheduling: delay normalization, duration warnings and `setTimeout`/`setInterval`.

use super::*;
use crate::modules::host_members::define_data;
use crate::modules::node_errors_shared_vm::ensure;
use quench_runtime::NativeArithmetic;
use std::time::Duration;

pub(crate) fn set_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    schedule_timer(context, args, false, true)
}

pub(crate) fn set_interval(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    schedule_timer(context, args, true, true)
}

pub(crate) fn schedule_timer(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    repeating: bool,
    initially_refed: bool,
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        return invalid_callback(context, "undefined");
    };
    if !context.is_callable_rooted(callback)? {
        return invalid_callback(context, "non-function");
    }
    let delay = timer_delay(context, args.get(1).copied())?;
    let id = node_state(context)
        .borrow_mut()
        .scheduler
        .reserve_shared_timer_id()
        .ok_or_else(|| RootedError::host("shared timer identifier space exhausted"))?;
    let api = timer_handle_api(context)?;
    let handle = new_timeout_handle(context, api, id, initially_refed)?;
    install_timeout_fields(context, handle, callback, args, &delay, repeating)?;
    let async_id = init_timeout_async(context, api, handle)?;
    queue_timeout(context, api, id, handle, async_id, &delay, repeating)?;
    Ok(handle)
}

/// A fresh `Timeout` object: destroyed-flag, scheduler id, prototype and initial reference state.
fn new_timeout_handle(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    id: u64,
    initially_refed: bool,
) -> Result<RootId, RootedError> {
    let handle = context.object_rooted()?;
    let live = context.boolean(false);
    define_data(
        context,
        handle,
        &[(Key::Name(TIMER_DESTROYED), live)],
        Attrs::ENUMERABLE,
    )?;
    bind_handle(context, handle, HandleKind::Timeout, id, initially_refed)?;
    ensure(
        context.set_prototype_rooted(handle, api.timeout_prototype)?,
        || RootedError::host("cannot install Timeout prototype"),
    )?;
    Ok(handle)
}

/// Index of the first extra argument `setTimeout(callback, delay, ...args)` passes on.
const TIMER_CALLBACK_ARGS_START: usize = 2;

/// The callback, its extra arguments, the delay and the repeat slots of a `Timeout`.
fn install_timeout_fields(
    context: &mut NativeContext<'_>,
    handle: RootId,
    callback: RootId,
    args: &[RootId],
    delay: &TimerDelay,
    repeating: bool,
) -> Result<(), RootedError> {
    install_timeout_callback(context, handle, callback, args)?;
    install_timeout_schedule(context, handle, delay, repeating)
}

/// The callback and the extra arguments a `Timeout` calls it with.
fn install_timeout_callback(
    context: &mut NativeContext<'_>,
    handle: RootId,
    callback: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    define_data(
        context,
        handle,
        &[(Key::Name(TIMER_CALLBACK), callback)],
        Attrs::ENUMERABLE,
    )?;
    let callback_args = if args.len() > TIMER_CALLBACK_ARGS_START {
        context.array_rooted(&args[TIMER_CALLBACK_ARGS_START..])?
    } else {
        context.undefined()
    };
    define_data(
        context,
        handle,
        &[(Key::Name(TIMER_ARGS), callback_args)],
        Attrs::ENUMERABLE,
    )
}

/// The delay of a `Timeout` and the delay it repeats at, or `null` when it runs once.
fn install_timeout_schedule(
    context: &mut NativeContext<'_>,
    handle: RootId,
    delay: &TimerDelay,
    repeating: bool,
) -> Result<(), RootedError> {
    define_data(
        context,
        handle,
        &[(Key::Name(TIMER_DELAY), delay.number)],
        Attrs::ENUMERABLE,
    )?;
    let repeat = if repeating {
        delay.number
    } else {
        context.null()
    };
    define_data(
        context,
        handle,
        &[(Key::Name(TIMER_REPEAT), repeat)],
        Attrs::ENUMERABLE,
    )
}

/// Allocates the async identity of a `Timeout` and emits its `init` hook.
fn init_timeout_async(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    handle: RootId,
) -> Result<u64, RootedError> {
    let async_id = crate::modules::async_hooks_shared_vm::create_context(&node_state(context));
    let async_id_value = context.number(async_id as f64);
    let async_id_member = [Member::Data(
        Key::Rooted(api.async_id_key),
        DataValue::Capture(0),
    )];
    install_members(
        context,
        handle,
        &async_id_member,
        Attrs::ENUMERABLE,
        &[async_id_value],
    )?;
    let primitive = context.boolean(false);
    let primitive_member = [Member::Data(
        Key::Rooted(api.primitive_key),
        DataValue::Capture(0),
    )];
    install_members(
        context,
        handle,
        &primitive_member,
        Attrs::ENUMERABLE,
        &[primitive],
    )?;
    crate::modules::async_hooks_shared_vm::emit_init(context, handle, "Timeout", async_id)?;
    Ok(async_id)
}

/// Queues the scheduler entry of a `Timeout` and records its reference state.
fn queue_timeout(
    context: &mut NativeContext<'_>,
    api: TimerHandleApi,
    id: u64,
    handle: RootId,
    async_id: u64,
    delay: &TimerDelay,
    repeating: bool,
) -> Result<(), RootedError> {
    // Read after the init hook, which may change the reference state.
    let refed = node_state(context)
        .borrow()
        .timer_handles
        .has_ref(HandleKind::Timeout, id);
    // The public callback/argument slots are canonical; the scheduler retains
    // only an invocation view and the original handle.
    let callback = SharedCallback {
        execution: Some(
            crate::modules::shared_event_loop::CallbackExecution::operation(
                None,
                async_id,
                context.retain(handle)?,
            ),
        ),
        callback: context.retain(api.timer_callback)?,
        receiver: context.retain(handle)?,
        args: Vec::new(),
    };
    let interval = repeating.then_some(delay.duration);
    node_state(context)
        .borrow_mut()
        .scheduler
        .queue_shared_timer(id, delay.duration, interval, refed, callback);
    Ok(())
}

#[derive(Default)]
pub(crate) struct TimerDurationWarnings {
    negative: bool,
    not_number: bool,
}

#[derive(Clone, Copy)]
enum TimerDurationWarning {
    Overflow,
    Negative,
    NotNumber,
}

/// Each warning's name and how its message describes the duration, in
/// [`TimerDurationWarning`] order.
const TIMER_DURATION_WARNINGS: [(&str, &str); 3] = [
    (
        "TimeoutOverflowWarning",
        "does not fit into a 32-bit signed integer.",
    ),
    ("TimeoutNegativeWarning", "is a negative number."),
    ("TimeoutNaNWarning", "is not a number."),
];

impl TimerDurationWarning {
    fn name(self) -> &'static str {
        TIMER_DURATION_WARNINGS[self as usize].0
    }
    fn detail(self) -> &'static str {
        TIMER_DURATION_WARNINGS[self as usize].1
    }
}

struct TimerDelay {
    duration: Duration,
    number: RootId,
}

fn timer_delay(
    context: &mut NativeContext<'_>,
    delay: Option<RootId>,
) -> Result<TimerDelay, RootedError> {
    let one = context.number(DEFAULT_TIMER_DELAY_MS as f64);
    let delay = delay.filter(|value| {
        !context
            .rooted_value(*value)
            .is_some_and(|value| value.is_undefined())
    });
    // Node's `after *= 1`: Core owns conversion hooks, Symbol/BigInt errors and NaN.
    let numeric = match delay {
        Some(delay) => context.arithmetic_rooted(NativeArithmetic::Multiply, delay, one)?,
        None => one,
    };
    let after = context
        .rooted_value(numeric)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("timer multiplication did not return a Number"))?;
    if after >= DEFAULT_TIMER_DELAY_MS as f64 && after <= MAX_TIMER_DELAY_MS as f64 {
        return Ok(TimerDelay {
            duration: Duration::from_millis(after.trunc() as u64),
            number: numeric,
        });
    }
    if let Some(warning) = duration_warning(context, after) {
        emit_duration_warning(context, warning, numeric)?;
    }
    Ok(TimerDelay {
        duration: Duration::from_millis(DEFAULT_TIMER_DELAY_MS),
        number: one,
    })
}

/// The warning an out-of-range delay raises, unless that warning was already raised.
fn duration_warning(context: &mut NativeContext<'_>, after: f64) -> Option<TimerDurationWarning> {
    let state = node_state(context);
    let mut state = state.borrow_mut();
    let warnings = &mut state.timer_duration_warnings;
    if after > MAX_TIMER_DELAY_MS as f64 {
        Some(TimerDurationWarning::Overflow)
    } else if after < 0.0 && !warnings.negative {
        warnings.negative = true;
        Some(TimerDurationWarning::Negative)
    } else if after.is_nan() && !warnings.not_number {
        warnings.not_number = true;
        Some(TimerDurationWarning::NotNumber)
    } else {
        None
    }
}

/// Emits the process warning of a duration warning, naming the coerced delay.
fn emit_duration_warning(
    context: &mut NativeContext<'_>,
    warning: TimerDurationWarning,
    numeric: RootId,
) -> Result<(), RootedError> {
    let api = timer_handle_api(context)?;
    let undefined = context.undefined();
    let number = context.call_rooted(api.number_string, undefined, &[numeric])?;
    let number = context
        .string_text(number)?
        .ok_or_else(|| RootedError::host("Number string conversion failed"))?;
    let message = context.string_rooted(&format!(
        "{number} {}\nTimeout duration was set to 1.",
        warning.detail()
    ));
    let kind = context.string_rooted(warning.name());
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let emit = get(context, process, "emitWarning")?;
    context.call_rooted(emit, process, &[message, kind])?;
    Ok(())
}

quench_runtime::snap_struct!(TimerDurationWarnings {
    negative,
    not_number
});
