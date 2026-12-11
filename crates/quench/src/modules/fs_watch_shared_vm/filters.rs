//! The `ignore` predicates of a watch: a matcher list, a glob pattern, or a regular
//! expression, each answering whether a filename is ignored.

use crate::modules::js::{get, is_nullish, node_state};
use quench_runtime::{NativeContext, RootId, RootedError, Value};

/// The watch API's `regexpExec`, the `RegExp.prototype.exec` the predicates call.
fn regexp_exec(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let api = state
        .borrow()
        .modules
        .fs_watch
        .api
        .ok_or_else(|| RootedError::host("watch API missing"))?;
    get(context, api, "regexpExec")
}

pub(crate) fn ignore(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let array = context.host_function_data()?;
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let mut index = 0;
    loop {
        let length = get(context, array, "length")?;
        let length = context
            .rooted_value(length)
            .and_then(Value::as_number)
            .unwrap_or(0.0) as usize;
        if index >= length {
            return Ok(context.boolean(false));
        }
        let key = context.string_rooted(&index.to_string());
        let callback = context.get_property_rooted(array, key)?;
        let matched = context.call_rooted(callback, array, &[filename])?;
        if context.truthy_rooted(matched)? {
            return Ok(context.boolean(true));
        }
        index += 1;
    }
}

pub(crate) fn ignore_pattern(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let filename = context.to_string(filename)?;
    let basename = get(context, data, "basename")?;
    let candidate = if context.truthy_rooted(basename)? {
        filename.rsplit('/').next().unwrap_or(&filename)
    } else {
        &filename
    };
    let dot = get(context, data, "dot")?;
    if candidate.starts_with('.') && !context.truthy_rooted(dot)? {
        return Ok(context.boolean(false));
    }
    let regexp = get(context, data, "regexp")?;
    let exec = regexp_exec(context)?;
    let candidate = context.string_rooted(candidate);
    let result = context.call_rooted(exec, regexp, &[candidate])?;
    Ok(context.boolean(!is_nullish(context, result)))
}

pub(crate) fn ignore_regexp(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let regexp = context.host_function_data()?;
    let exec = regexp_exec(context)?;
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let result = context.call_rooted(exec, regexp, &[filename])?;
    Ok(context.boolean(!is_nullish(context, result)))
}
