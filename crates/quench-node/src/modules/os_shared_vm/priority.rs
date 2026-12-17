//! `os.getPriority` and `os.setPriority`: the argument checks and the binding calls.
use super::*;
use crate::modules::util_shared_vm::{validate_int32, validate_integer_in};

/// `os.constants.priority`'s bounds, which `setPriority` validates against.
const PRIORITY_HIGHEST: f64 = -20.0;
const PRIORITY_LOW: f64 = 19.0;

/// `os.getPriority(pid)`.
pub(crate) fn get_priority(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let pid = match args.first().copied().filter(|pid| {
        !context
            .rooted_value(*pid)
            .is_some_and(|value| value.is_undefined())
    }) {
        Some(pid) => {
            validate_int32(context, pid, "pid")?;
            pid
        }
        None => context.number(0.0),
    };
    checked(
        context,
        crate::modules::os_binding_shared_vm::get_priority,
        &[pid],
    )
}

/// `setPriority([pid, ]priority)`: a lone argument is the priority of the current process.
fn priority_arguments(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    undefined: RootId,
) -> (RootId, RootId) {
    let first = args.first().copied().unwrap_or(undefined);
    let second = args.get(1).copied().unwrap_or(undefined);
    if context
        .rooted_value(second)
        .is_some_and(|value| value.is_undefined())
    {
        (context.number(0.0), first)
    } else {
        (first, second)
    }
}

/// `os.setPriority([pid, ]priority)`.
pub(crate) fn set_priority(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let (pid, priority) = priority_arguments(context, args, undefined);
    validate_int32(context, pid, "pid")?;
    validate_integer_in(
        context,
        priority,
        "priority",
        PRIORITY_HIGHEST,
        PRIORITY_LOW,
    )?;
    let ctx = context.object_rooted()?;
    let status = crate::modules::os_binding_shared_vm::set_priority(
        context,
        undefined,
        &[pid, priority, ctx],
    )?;
    if context.to_number(status)? != 0.0 {
        return Err(crate::modules::util_system_error_shared_vm::system_error(
            context, ctx,
        )?);
    }
    Ok(undefined)
}
