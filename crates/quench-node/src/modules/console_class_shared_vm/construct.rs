//! `new Console(...)`: reads the streams, error flag and group indentation the constructor was
//! given, checks the streams are writable, and installs the instance's members.

use super::{
    attach_state, class, install_instance_members, new_map, DEFAULT_GROUP_INDENTATION,
    IGNORE_ERRORS_ARGUMENT, MAX_GROUP_INDENTATION, STDERR_ARGUMENT,
};
use crate::modules::js::{arg, get, Context};
use crate::modules::node_errors_shared_vm::ensure;
use quench_runtime::{RootId, RootedError};

fn writable(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(stream)? {
        return Ok(false);
    }
    let write = get(c, stream, "write")?;
    c.is_callable_rooted(write)
}

fn writable_stream_error(c: &mut Context<'_>, name: &str) -> RootedError {
    match c.type_error_rooted(&format!(
        "Console expects a writable stream instance for {name}"
    )) {
        Ok(error) => match crate::modules::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::CONSOLE_WRITABLE_STREAM,
        ) {
            Ok(()) => c.throw(error),
            Err(error) => error,
        },
        Err(error) => error,
    }
}

/// `new Console(stdout, stderr, ignoreErrors)` or `new Console({ stdout, stderr,
/// ignoreErrors, groupIndentation })`; without `new`, constructs.
pub(crate) fn constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if c.new_target_rooted().is_none() {
        let class = class(c)?;
        return c.construct_rooted(class, class, args);
    }
    let options = arg(c, args, 0);
    let by_position = !c.truthy_rooted(options)? || writable(c, options)?;
    let (stdout, stderr, ignore, indentation) = constructor_streams(c, args, options, by_position)?;
    ensure(writable(c, stdout)?, || writable_stream_error(c, "stdout"))?;
    ensure(writable(c, stderr)?, || writable_stream_error(c, "stderr"))?;
    let indentation = group_indentation(c, indentation)?;
    let ignore_errors = c
        .rooted_value(ignore)
        .is_none_or(|value| value.is_undefined())
        || c.truthy_rooted(ignore)?;
    let ignore = c.boolean(ignore_errors);
    let times = new_map(c)?;
    install_instance_members(c, receiver, [stdout, stderr, ignore, times])?;
    attach_state(c, receiver, ignore_errors, indentation)?;
    Ok(c.undefined())
}

/// The streams, error flag and group indentation `new Console` was given, by position or in an
/// options object; `stderr` defaults to `stdout`.
fn constructor_streams(
    c: &mut Context<'_>,
    args: &[RootId],
    options: RootId,
    by_position: bool,
) -> Result<(RootId, RootId, RootId, RootId), RootedError> {
    let (stdout, stderr, ignore, indentation) = if by_position {
        (
            options,
            arg(c, args, STDERR_ARGUMENT),
            arg(c, args, IGNORE_ERRORS_ARGUMENT),
            c.undefined(),
        )
    } else {
        let stdout = get(c, options, "stdout")?;
        let stderr = get(c, options, "stderr")?;
        let ignore = get(c, options, "ignoreErrors")?;
        let indentation = get(c, options, "groupIndentation")?;
        (stdout, stderr, ignore, indentation)
    };
    let stderr = if c
        .rooted_value(stderr)
        .is_some_and(|value| value.is_undefined())
    {
        stdout
    } else {
        stderr
    };
    Ok((stdout, stderr, ignore, indentation))
}

/// The group indentation `new Console` takes: the default when undefined, else an integer up to
/// `MAX_GROUP_INDENTATION`.
fn group_indentation(c: &mut Context<'_>, indentation: RootId) -> Result<f64, RootedError> {
    if c.rooted_value(indentation)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(DEFAULT_GROUP_INDENTATION);
    }
    let maximum = c.number(MAX_GROUP_INDENTATION);
    crate::modules::util_shared_vm::validate_integer(
        c,
        indentation,
        "groupIndentation",
        0.0,
        maximum,
    )
}
