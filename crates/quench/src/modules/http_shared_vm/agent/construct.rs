//! `new Agent(options)`: the agent's own copy of its options, the pool limits they default to,
//! and the validation of `scheduling` and `maxTotalSockets`.

use super::{DEFAULT_PORT, Member, SCHEDULINGS};
use crate::modules::http_shared_vm::{Class, class, function, inspect};
use crate::modules::js::{Context, Outcome, get, is_undefined, put};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};
use crate::modules::stream_shared_vm::{on, put_bool, put_number};
use quench_runtime::{RootId, RootedError};

const DEFAULT_KEEP_ALIVE_MSECS: f64 = 1000.0;
const DEFAULT_MAX_FREE_SOCKETS: f64 = 256.0;
const DEFAULT_KEEP_ALIVE_TIMEOUT_BUFFER: f64 = 1000.0;

/// `new Agent(options)`.
pub(super) fn construct(c: &mut Context<'_>, this: RootId, options: RootId) -> Outcome {
    let agent_class = class(c, Class::Agent)?;
    if c.new_target_rooted().is_none()
        && !(c.is_object_rooted(this)? && c.instance_of_rooted(this, agent_class)?)
    {
        return c.construct_rooted(agent_class, agent_class, &[options]);
    }
    let emitter = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.class(crate::modules::stream_shared_vm::Class::Emitter)
    })?;
    c.call_rooted(emitter, this, &[])?;
    let own = copy_options(c, options)?;
    put(c, this, "options", own)?;
    put_number(c, this, "defaultPort", DEFAULT_PORT)?;
    let protocol = c.string_rooted("http:");
    put(c, this, "protocol", protocol)?;
    let no_delay = get(c, own, "noDelay")?;
    if is_undefined(c, no_delay) {
        put_bool(c, own, "noDelay", true)?;
    }
    let null = c.null();
    put(c, own, "path", null)?;
    for pool in ["requests", "sockets", "freeSockets"] {
        let value = c.null_object_rooted()?;
        put(c, this, pool, value)?;
    }
    let (scheduling, max_total) = apply_limits(c, this, own, agent_class)?;
    check_scheduling(c, scheduling)?;
    set_max_total(c, this, max_total)?;
    let free = function(c, Member::OnFree, "", &[])?;
    on(c, this, "free", free)?;
    Ok(this)
}

/// `{ __proto__: null, ...options }`: the agent's own copy of its options.
fn copy_options(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let own = c.null_object_rooted()?;
    if c.is_object_rooted(options)? {
        for key in c.enumerable_own_keys_rooted(options, true, true)? {
            let value = c.get_property_rooted(options, key)?;
            c.set_property_rooted(own, key, value, own)?;
        }
    }
    Ok(own)
}

/// Sets the connection limits and pool policy of `this` from `own`, each with its default.
/// Returns the `scheduling` and `maxTotalSockets` values the caller validates.
fn apply_limits(
    c: &mut Context<'_>,
    this: RootId,
    own: RootId,
    agent_class: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let or_default = |c: &mut Context<'_>, name: &str, default: RootId| -> Outcome {
        let value = get(c, own, name)?;
        Ok(if c.truthy_rooted(value)? {
            value
        } else {
            default
        })
    };
    let keep_alive_msecs = c.number(DEFAULT_KEEP_ALIVE_MSECS);
    let value = or_default(c, "keepAliveMsecs", keep_alive_msecs)?;
    put(c, this, "keepAliveMsecs", value)?;
    let no = c.boolean(false);
    let value = or_default(c, "keepAlive", no)?;
    put(c, this, "keepAlive", value)?;
    let default_max = get(c, agent_class, "defaultMaxSockets")?;
    let value = or_default(c, "maxSockets", default_max)?;
    put(c, this, "maxSockets", value)?;
    let max_free = c.number(DEFAULT_MAX_FREE_SOCKETS);
    let value = or_default(c, "maxFreeSockets", max_free)?;
    put(c, this, "maxFreeSockets", value)?;
    let lifo = c.string_rooted(SCHEDULINGS[1]);
    let scheduling = or_default(c, "scheduling", lifo)?;
    put(c, this, "scheduling", scheduling)?;
    let max_total = get(c, own, "maxTotalSockets")?;
    put(c, this, "maxTotalSockets", max_total)?;
    put_number(c, this, "totalSocketCount", 0.0)?;
    let keylog = function(c, Member::MaybeEnableKeylog, "maybeEnableKeylog", &[])?;
    on(c, this, "newListener", keylog)?;
    let buffer = keep_alive_timeout_buffer(c, own)?;
    put_number(c, this, "agentKeepAliveTimeoutBuffer", buffer)?;
    Ok((scheduling, max_total))
}

/// `agentKeepAliveTimeoutBuffer`: a non-negative finite number, else its default.
fn keep_alive_timeout_buffer(c: &mut Context<'_>, own: RootId) -> Result<f64, RootedError> {
    let buffer = get(c, own, "agentKeepAliveTimeoutBuffer")?;
    Ok(
        match c.rooted_value(buffer).and_then(|value| value.as_number()) {
            Some(value) if value >= 0.0 && value.is_finite() => value,
            _ => DEFAULT_KEEP_ALIVE_TIMEOUT_BUFFER,
        },
    )
}

/// Rejects a `scheduling` that is neither `fifo` nor `lifo`.
fn check_scheduling(c: &mut Context<'_>, scheduling: RootId) -> Result<(), RootedError> {
    let scheduling_text = c.string_text(scheduling)?;
    if scheduling_text
        .as_deref()
        .is_some_and(|text| SCHEDULINGS.contains(&text))
    {
        return Ok(());
    }
    let shown = inspect(c, scheduling)?;
    Err(throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_VALUE,
        &format!("The argument 'scheduling' must be one of: 'fifo', 'lifo'. Received {shown}"),
    ))
}

/// `maxTotalSockets`: `Infinity` when unset, else a number of at least 1.
fn set_max_total(c: &mut Context<'_>, this: RootId, max_total: RootId) -> Result<(), RootedError> {
    if is_undefined(c, max_total) {
        return put_number(c, this, "maxTotalSockets", f64::INFINITY);
    }
    let Some(total) = c
        .rooted_value(max_total)
        .and_then(|value| value.as_number())
    else {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(
                c,
                max_total,
                "maxTotalSockets",
                "number",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    };
    if total.is_nan() || total < 1.0 {
        let received = crate::modules::util_shared_vm::range_error_received(c, max_total)?;
        return Err(throw_coded(
            c,
            ErrorClass::RangeError,
            crate::modules::codes::OUT_OF_RANGE,
            &format!(
                "The value of \"maxTotalSockets\" is out of range. It must be >= 1. Received {received}"
            ),
        ));
    }
    Ok(())
}
