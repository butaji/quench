//! `process.cpuUsage(prevValue)` and `process.threadCpuUsage(prevValue)`: the CPU reading less
//! the previous reading, which is validated the way Node validates it.
use super::*;
use crate::modules::{console_format_shared_vm, node_errors_shared_vm, util_shared_vm};

/// `process.cpuUsage()`'s and `process.threadCpuUsage()`'s fields.
const CPU_FIELDS: [&str; 2] = ["user", "system"];

/// Whether a previous CPU reading's field can be subtracted: a number in `[0, 2^53 - 1]`.
fn previous_value_is_valid(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .and_then(|value| value.as_number())
        .is_some_and(|number| (0.0..=quench_runtime::units::MAX_SAFE_INTEGER).contains(&number))
}

/// `cpuUsage(prevValue)` over `who`'s reading: the reading, less `prevValue` when given.
fn public_cpu(
    c: &mut Context<'_>,
    args: &[RootId],
    who: libc::c_int,
) -> Result<RootId, RootedError> {
    let previous = args.first().copied().unwrap_or_else(|| c.undefined());
    let has_previous = c.truthy_rooted(previous)?;
    let mut prior = [0.0; CPU_FIELDS.len()];
    if has_previous {
        for (index, field) in CPU_FIELDS.iter().enumerate() {
            let value = if c.is_object_rooted(previous)? {
                get(c, previous, field)?
            } else {
                c.undefined()
            };
            if !previous_value_is_valid(c, value) {
                if index == 0 {
                    crate::modules::util_shared_vm::validate_object(c, previous, "prevValue")?;
                }
                let name = format!("prevValue.{field}");
                if c.rooted_value(value)
                    .and_then(|value| value.as_number())
                    .is_none()
                {
                    return Err(util_shared_vm::argument_type_error(
                        c, value, &name, "number",
                    )?);
                }
                return Err(invalid_property_range(c, &name, value)?);
            }
            prior[index] = c.to_number(value)?;
        }
    }
    let current = cpu_values(who)?;
    let values = [current[0] - prior[0], current[1] - prior[1]];
    record(c, &CPU_FIELDS, &values)
}

/// `ERR_INVALID_ARG_VALUE.RangeError(name, value)`: "The property 'name' is invalid. Received …".
fn invalid_property_range(
    c: &mut Context<'_>,
    name: &str,
    value: RootId,
) -> Result<RootedError, RootedError> {
    let received = console_format_shared_vm::inspect(c, value, Default::default())?;
    let error = c.range_error_rooted(&format!(
        "The property '{name}' is invalid. Received {received}"
    ))?;
    node_errors_shared_vm::decorate_range_error(
        c,
        error,
        crate::modules::codes::INVALID_ARG_VALUE,
    )?;
    Ok(c.throw(error))
}

/// `process.cpuUsage(prevValue)`.
pub(crate) fn public_process_cpu(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    public_cpu(c, args, libc::RUSAGE_SELF)
}

/// `process.threadCpuUsage(prevValue)`.
pub(crate) fn public_thread_cpu(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    public_cpu(c, args, thread_rusage())
}
