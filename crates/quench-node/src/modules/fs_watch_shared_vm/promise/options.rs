//! The `fs.promises.watch` options: defaults filled in, then validated.
use crate::modules::event_target_shared_vm::Attrs;
use crate::modules::host_members::define_value;
use crate::modules::js::get;
use crate::modules::util_shared_vm::MAX_SAFE_INTEGER;
use quench_runtime::{NativeContext, RootId, RootedError};

const DEFAULT_MAX_QUEUE: f64 = 2048.0;

/// The range rule a `maxQueue` value violates, when it does.
fn max_queue_rule(number: f64) -> Option<String> {
    if !number.is_finite() || number.fract() != 0.0 {
        Some("an integer".to_owned())
    } else if number.abs() > MAX_SAFE_INTEGER {
        Some(format!(">= -{MAX_SAFE_INTEGER} && <= {MAX_SAFE_INTEGER}"))
    } else {
        None
    }
}

fn max_queue(context: &mut NativeContext<'_>, value: RootId) -> Result<(), RootedError> {
    let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    else {
        let error = crate::modules::util_shared_vm::argument_type_error(
            context,
            value,
            "options.maxQueue",
            "number",
        )?;
        return Err(crate::modules::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    };
    if let Some(rule) = max_queue_rule(number) {
        let received = crate::modules::util_shared_vm::range_error_received(context, value)?;
        let message = format!(
            "The value of \"options.maxQueue\" is out of range. It must be {rule}. Received {received}"
        );
        return Err(crate::modules::util_shared_vm::out_of_range_message(
            context,
            &message,
            crate::modules::util_shared_vm::Decoration::Hidden,
        ));
    }
    Ok(())
}

/// A copy of the options with every watch default filled in.
pub(super) fn saved_options(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let saved = context.object_rooted()?;
    for name in [
        "persistent",
        "recursive",
        "encoding",
        "maxQueue",
        "overflow",
        "signal",
        "ignore",
    ] {
        let mut value = get(context, options, name)?;
        if context
            .rooted_value(value)
            .is_some_and(|value| value.is_undefined())
        {
            value = match name {
                "persistent" => context.boolean(true),
                "recursive" => context.boolean(false),
                "encoding" => context.string_rooted("utf8"),
                "maxQueue" => context.number(DEFAULT_MAX_QUEUE),
                "overflow" => context.string_rooted("ignore"),
                _ => value,
            };
        }
        {
            define_value(context, saved, name, value, Attrs::ENUMERABLE)?;
        }
    }
    Ok(saved)
}

pub(super) fn validate_saved_options(
    context: &mut NativeContext<'_>,
    saved: RootId,
) -> Result<(), RootedError> {
    for name in ["persistent", "recursive"] {
        let value = get(context, saved, name)?;
        super::super::boolean_option(context, value, &format!("options.{name}"), false)?;
    }
    let capacity = get(context, saved, "maxQueue")?;
    max_queue(context, capacity)?;
    let overflow = get(context, saved, "overflow")?;
    let overflow_text = context.string_text(overflow)?;
    if !matches!(overflow_text.as_deref(), Some("ignore" | "error")) {
        let inspect = crate::modules::util_shared_vm::internal_inspect(context)?;
        let undefined = context.undefined();
        let detail = context.call_rooted(inspect, undefined, &[overflow])?;
        let detail = context.to_string(detail)?;
        let error = context.type_error_rooted(&format!(
            "The property 'options.overflow' must be one of: 'ignore', 'error'. Received {detail}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        crate::modules::node_errors_shared_vm::hide_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        return Err(context.throw(error));
    }
    Ok(())
}
