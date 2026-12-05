//! `node:v8` object queries over the heap: `queryObjects` and its counts and summaries.

use super::{validate_object, warn_experimental_once};
use crate::modules::js::{Context, arg, get, is_undefined};
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{NativeContext, RootId, RootedError};

const QUERY_FORMATS: [&str; 2] = ["count", "summary"];

const SUMMARY_FORMAT: &str = "summary";

const QUERY_OBJECTS_WARNING: &str =
    "v8.queryObjects() is an experimental feature and might change at any time";

/// `options.format`: `count` by default, else one of `QUERY_FORMATS`.
fn query_format(c: &mut Context<'_>, options: RootId) -> Result<&'static str, RootedError> {
    let format = if is_undefined(c, options) {
        c.undefined()
    } else {
        validate_object(c, options, "options")?;
        get(c, options, "format")?
    };
    let format = if c.truthy_rooted(format)? {
        format
    } else {
        c.string_rooted(QUERY_FORMATS[0])
    };
    let text = c.string_text(format)?;
    let Some(&format) = text
        .as_deref()
        .and_then(|text| QUERY_FORMATS.iter().find(|candidate| **candidate == text))
    else {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            format,
            "options.format",
            "is invalid",
        )?);
    };
    Ok(format)
}

/// `queryObjects(constructor, options)`: how many live objects `constructor.prototype`
/// heads the prototype of, or their summaries.
pub(crate) fn query_objects_public(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let constructor = arg(c, args, 0);
    validate_function(c, constructor, "constructor")?;
    let options = arg(c, args, 1);
    let format = query_format(c, options)?;
    warn_experimental_once(c, "\0warned:v8.queryObjects", QUERY_OBJECTS_WARNING)?;
    let prototype = get(c, constructor, "prototype")?;
    let objects = query_objects(c, receiver, &[prototype])?;
    let objects = c.array_like_values_rooted(objects)?;
    if format != SUMMARY_FORMAT {
        return Ok(c.number(objects.len() as f64));
    }
    let mut summaries = Vec::with_capacity(objects.len());
    for object in objects {
        let options = crate::modules::console_format_shared_vm::Options {
            depth: Some(0.0),
            ..Default::default()
        };
        let summary = crate::modules::console_format_shared_vm::inspect(c, object, options)?;
        summaries.push(c.string_rooted(&summary));
    }
    c.array_rooted(&summaries)
}

/// `internalBinding('internal_only_v8').queryObjects(prototype)`: the heap's objects whose
/// prototype is `prototype`.
pub(crate) fn query_objects(
    context: &mut NativeContext<'_>,
    _receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let prototype = args.first().copied().unwrap_or_else(|| context.undefined());
    let objects = context.objects_with_prototype_rooted(prototype)?;
    context.array_rooted(&objects)
}
