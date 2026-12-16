//! ANSI color facts and native util.styleText policy.
use crate::host::shared_vm::operation;
use crate::modules::js::{THIRD_ARGUMENT, get, is_nullish, set};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::units::HEXADECIMAL_RADIX;
use quench_runtime::{NativeContext, RootId, RootedError};

#[path = "util_style_shared_vm/cache.rs"]
mod cache;
use cache::{CachedStyle, cached_style_text};
use crate::modules::node_errors_shared_vm::ensure;

const DEFAULT_FOREGROUND: u16 = 39;
const BOLD: u16 = 1;
const DIM: u16 = 2;
/// The digits of a `#rgb` color, one per channel.
const SHORT_HEX_LEN: usize = 3;
/// The digits of a `#rrggbb` color, two per channel.
const LONG_HEX_LEN: usize = 6;
/// The red, green and blue channels of a color.
const COLOR_CHANNELS: usize = 3;
/// The hex digits that encode one channel of a `#rrggbb` color.
const CHANNEL_DIGITS: usize = 2;
/// The `getColorDepth()` value of a terminal without color: two bits, so at most monochrome.
const MONOCHROME_DEPTH: f64 = 2.0;
/// `util.styleText`, reading colors from `inspect.colors`.
pub(crate) fn function(
    context: &mut NativeContext<'_>,
    inspect: RootId,
) -> Result<RootId, RootedError> {
    let null = context.null();
    let data = context.array_rooted(&[inspect, null])?;
    context.host_function_named_with_data(operation!("styleText"), "styleText", data)
}

#[derive(Clone)]
struct Style {
    open: Vec<u16>,
    close: Vec<u16>,
    keep_close: bool,
}
impl Style {
    fn replace_inner(&self, text: &[u16]) -> Vec<u16> {
        let mut output = Vec::new();
        let mut cursor = 0;
        while cursor < text.len() {
            if !self.close.is_empty()
                && text[cursor..].starts_with(&self.close)
                && cursor + self.close.len() < text.len()
            {
                if self.keep_close {
                    output.extend_from_slice(&self.close);
                }
                output.extend_from_slice(&self.open);
                cursor += self.close.len();
            } else {
                output.push(text[cursor]);
                cursor += 1;
            }
        }
        output
    }
    fn apply(&self, text: &[u16]) -> Vec<u16> {
        let mut output = self.open.clone();
        output.extend(self.replace_inner(text));
        output.extend_from_slice(&self.close);
        output
    }
}
fn sequence(code: &str) -> Vec<u16> {
    format!("\x1b[{code}m").encode_utf16().collect()
}
fn codes(context: &mut NativeContext<'_>, value: RootId) -> Result<Style, RootedError> {
    let open = get(context, value, "0")?;
    let close = get(context, value, "1")?;
    let keep_close = context
        .rooted_value(open)
        .and_then(quench_runtime::Value::as_number)
        .is_some_and(|open| open == f64::from(BOLD) || open == f64::from(DIM));
    Ok(Style {
        open: sequence(&context.to_string(open)?),
        close: sequence(&context.to_string(close)?),
        keep_close,
    })
}
fn hex(format: &str) -> Option<Style> {
    let value = format.strip_prefix('#')?;
    if !matches!(value.len(), SHORT_HEX_LEN | LONG_HEX_LEN)
        || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    let expanded = if value.len() == SHORT_HEX_LEN {
        value
            .chars()
            .flat_map(|character| [character, character])
            .collect::<String>()
    } else {
        value.to_owned()
    };
    let rgb = (0..COLOR_CHANNELS)
        .map(|channel| {
            let start = channel * CHANNEL_DIGITS;
            u8::from_str_radix(&expanded[start..start + CHANNEL_DIGITS], HEXADECIMAL_RADIX).ok()
        })
        .collect::<Option<Vec<_>>>()?;
    let [red, green, blue] = rgb.as_slice() else {
        return None;
    };
    Some(Style {
        open: sequence(&format!("38;2;{red};{green};{blue}")),
        close: sequence(&DEFAULT_FOREGROUND.to_string()),
        keep_close: false,
    })
}

pub(crate) fn style_text(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let format = args.first().copied().unwrap_or(undefined);
    let text = args.get(1).copied().unwrap_or(undefined);
    let options = args.get(THIRD_ARGUMENT).copied().unwrap_or(undefined);
    let validate = validate_option(context, options, undefined)?;
    let data = context.host_function_data()?;
    let inspect = get(context, data, "0")?;
    let format_text = context.string_text(format)?;
    let units = context.string_code_units(text)?;
    let cached = CachedStyle {
        data,
        inspect,
        format,
        text,
    };
    if let Some(styled) = cached_style_text(context, validate, cached, &format_text, &units)? {
        return Ok(styled);
    }
    let units = required_text(context, text, units)?;
    check_options_object(context, options)?;
    let validate = validate_flag(context, validate)?;
    let skip = skips_colors(context, options, validate, undefined)?;
    let formats = format_list(context, format)?;
    let colors = get(context, inspect, "colors")?;
    let mut layers = Layers {
        processed: units,
        opening: Vec::new(),
        closing: Vec::new(),
    };
    apply_formats(context, inspect, colors, formats, skip, &mut layers)?;
    if skip {
        return Ok(text);
    }
    Ok(context.string_units_rooted(&layers.finish()))
}

/// The text as a string, or the argument type error Node raises for it.
fn required_text(
    context: &mut NativeContext<'_>,
    text: RootId,
    units: Option<Vec<u16>>,
) -> Result<Vec<u16>, RootedError> {
    match units {
        Some(units) => Ok(units),
        None => Err(super::util_shared_vm::argument_type_error(
            context, text, "text", "string",
        )?),
    }
}

/// The formats as an array, a single format being wrapped in one.
fn format_list(context: &mut NativeContext<'_>, format: RootId) -> Result<RootId, RootedError> {
    if context.is_array_rooted(format)? {
        Ok(format)
    } else {
        context.array_rooted(&[format])
    }
}

/// `options.validateStream`, defaulting to `true` when absent.
fn validate_option(
    context: &mut NativeContext<'_>,
    options: RootId,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let validate = if is_nullish(context, options) {
        undefined
    } else {
        get(context, options, "validateStream")?
    };
    Ok(if is_nullish(context, validate) {
        context.boolean(true)
    } else {
        validate
    })
}

/// Applies each requested format to the layers, closing the iterator on failure.
fn apply_formats(
    context: &mut NativeContext<'_>,
    inspect: RootId,
    colors: RootId,
    formats: RootId,
    skip: bool,
    layers: &mut Layers,
) -> Result<(), RootedError> {
    let iterator = context.iterator_rooted(formats)?;
    while let Some(format) = context.iterator_step_rooted(&iterator)? {
        if let Err(error) = apply_format(context, inspect, colors, format, skip, layers) {
            let _ = context.iterator_close_rooted(&iterator);
            return Err(error);
        }
        context.release_root(format);
    }
    Ok(())
}

fn check_options_object(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    let undefined = context
        .rooted_value(options)
        .is_some_and(|value| value.is_undefined());
    if !undefined
        && (!context.is_object_rooted(options)?
            || context.is_callable_rooted(options)?
            || context.is_array_rooted(options)?)
    {
        return Err(super::util_shared_vm::argument_type_error(
            context, options, "options", "object",
        )?);
    }
    Ok(())
}

fn validate_flag(context: &mut NativeContext<'_>, validate: RootId) -> Result<bool, RootedError> {
    match context
        .rooted_value(validate)
        .and_then(quench_runtime::Value::as_bool)
    {
        Some(validate) => Ok(validate),
        None => Err(super::util_shared_vm::argument_type_error(
            context,
            validate,
            "options.validateStream",
            "boolean",
        )?),
    }
}

/// Whether styling is skipped because the validated stream does not colorize.
fn skips_colors(
    context: &mut NativeContext<'_>,
    options: RootId,
    validate: bool,
    undefined: RootId,
) -> Result<bool, RootedError> {
    if !validate {
        return Ok(false);
    }
    let stream = if is_nullish(context, options) {
        undefined
    } else {
        get(context, options, "stream")?
    };
    let stream = if is_nullish(context, stream) {
        let global = context.global_root()?;
        let process = get(context, global, "process")?;
        get(context, process, "stdout")?
    } else {
        stream
    };
    ensure(!valid_stream(context, stream)?, || super::util_shared_vm::argument_type_error(
            context,
            stream,
            "stream",
            "ReadableStream, WritableStream, or Stream",
        )?)?;
    Ok(!should_colorize(context, stream)?)
}

/// The text with its styles wrapped around it, innermost first.
struct Layers {
    processed: Vec<u16>,
    opening: Vec<u16>,
    closing: Vec<u16>,
}
impl Layers {
    fn finish(self) -> Vec<u16> {
        let mut output = self.opening;
        output.extend(self.processed);
        output.extend(self.closing);
        output
    }
}

fn apply_format(
    context: &mut NativeContext<'_>,
    inspect: RootId,
    colors: RootId,
    format: RootId,
    skip: bool,
    layers: &mut Layers,
) -> Result<(), RootedError> {
    let name = context.string_text(format)?;
    if name.as_deref() == Some("none") {
        return Ok(());
    }
    let style = if let Some(name) = name.as_deref().filter(|name| name.starts_with('#')) {
        let Some(style) = hex(name) else {
            return invalid_format(context, inspect, format, true).map(|_| ());
        };
        if skip {
            return Ok(());
        }
        style
    } else {
        let value = context.get_property_rooted(colors, format)?;
        if !context.truthy_rooted(value)? {
            return invalid_format(context, inspect, format, false).map(|_| ());
        }
        codes(context, value)?
    };
    layers.opening.extend_from_slice(&style.open);
    layers.closing.splice(0..0, style.close.iter().copied());
    layers.processed = style.replace_inner(&layers.processed);
    Ok(())
}

fn stream_method(
    context: &mut NativeContext<'_>,
    stream: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    let value = get(context, stream, name)?;
    context.is_callable_rooted(value)
}
fn node_stream(context: &mut NativeContext<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !context.truthy_rooted(stream)? {
        return Ok(false);
    }
    for name in ["_readableState", "_writableState"] {
        let value = get(context, stream, name)?;
        if context.truthy_rooted(value)? {
            return Ok(true);
        }
    }
    Ok(
        (stream_method(context, stream, "write")? && stream_method(context, stream, "on")?)
            || (stream_method(context, stream, "pipe")? && stream_method(context, stream, "on")?),
    )
}
fn valid_stream(context: &mut NativeContext<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !context.truthy_rooted(stream)? {
        return Ok(false);
    }
    if !node_stream(context, stream)?
        && stream_method(context, stream, "pipeThrough")?
        && stream_method(context, stream, "getReader")?
        && stream_method(context, stream, "cancel")?
    {
        return Ok(true);
    }
    if !node_stream(context, stream)?
        && stream_method(context, stream, "getWriter")?
        && stream_method(context, stream, "abort")?
    {
        return Ok(true);
    }
    node_stream(context, stream)
}

/// `shouldColorize(stream)` (internal/util/colors.js).
pub(crate) fn should_colorize(
    context: &mut NativeContext<'_>,
    stream: RootId,
) -> Result<bool, RootedError> {
    if let Some(forced) = forced_color(context)? {
        return Ok(forced);
    }
    terminal_color(context, stream)
}

/// `FORCE_COLOR` when it is set: its value decides, so `None` leaves the stream to decide.
fn forced_color(context: &mut NativeContext<'_>) -> Result<Option<bool>, RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let env = get(context, process, "env")?;
    let forced = get(context, env, "FORCE_COLOR")?;
    if context
        .rooted_value(forced)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    Ok(Some(matches!(
        context.string_text(forced)?.as_deref(),
        Some("" | "1" | "true" | "2" | "3")
    )))
}

/// A terminal stream colorizes unless its `getColorDepth()` reports monochrome.
fn terminal_color(context: &mut NativeContext<'_>, stream: RootId) -> Result<bool, RootedError> {
    let tty = get(context, stream, "isTTY")?;
    if !context.truthy_rooted(tty)? {
        return Ok(false);
    }
    let depth = get(context, stream, "getColorDepth")?;
    if !context.is_callable_rooted(depth)? {
        return Ok(true);
    }
    let depth = context.call_rooted(depth, stream, &[])?;
    let monochrome = context.number(MONOCHROME_DEPTH);
    context.greater_than_rooted(depth, monochrome)
}
fn invalid_format(
    context: &mut NativeContext<'_>,
    inspect: RootId,
    format: RootId,
    hex: bool,
) -> Result<RootId, RootedError> {
    let requirement = if hex {
        "must be a valid hex color (#RGB or #RRGGBB)".to_owned()
    } else {
        let colors = get(context, inspect, "colors")?;
        let mut names = Vec::new();
        for key in context.own_keys_rooted(colors)? {
            if let Some(name) = context.string_text(key)? {
                names.push(format!("'{name}'"));
            }
        }
        format!("must be one of: {}", names.join(", "))
    };
    let received = if context.string_code_units(format)?.is_some() {
        let undefined = context.undefined();
        let value = super::util_shared_vm::inspect_quote(context, undefined, &[format])?;
        context.to_string(value)?
    } else {
        let undefined = context.undefined();
        let value = context.call_rooted(inspect, undefined, &[format])?;
        context.to_string(value)?
    };
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_VALUE,
        &format!("The argument 'format' {requirement}. Received {received}"),
    ))
}
