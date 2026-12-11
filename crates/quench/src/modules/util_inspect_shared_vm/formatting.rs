//! The entry points of `util.format`, `util.formatWithOptions` and `util.inspect`: the `%`
//! specifiers over UTF-16 code units, `%s`'s built-in test, and the `stylize` a custom
//! inspector receives.

use super::inspector::inspect_value;
use super::options::{Compact, Options, Stylize};
use super::primitives::{number_text, primitive_text, stylize_with_color};
use super::tables::BUILT_IN_OBJECTS;
use super::*;
use crate::modules::querystring_shared_vm::PERCENT;

/// `%s` inspects with `compact: 3`.
const STRING_SPECIFIER_COMPACT_LEVELS: f64 = 3.0;
/// `%o` inspects with `depth: 4`.
const OBJECT_SPECIFIER_DEPTH: f64 = 4.0;

/// What one `%` specifier expands to.
enum Expansion {
    /// The text of the argument the specifier consumed.
    Text(String),
    /// `%%`: one literal `%`.
    Percent,
    /// Not a specifier: the `%` is written as it is.
    Unknown,
}

/// `formatWithOptionsInternal`: the `util.format` algorithm over UTF-16 code units.
pub(crate) fn format_with_options(
    c: &mut Context<'_>,
    options: Option<RootId>,
    args: &[RootId],
) -> Result<Vec<u16>, RootedError> {
    let mut prepared = None;
    let mut output = Vec::new();
    let mut join: &[u16] = &[];
    let mut next = 0;
    if let Some(first) = leading_string(c, args) {
        let units = c.string_code_units(first)?.unwrap_or_default();
        if args.len() == 1 {
            return Ok(units);
        }
        let last = expand_template(
            c,
            options,
            &mut prepared,
            &units,
            args,
            &mut next,
            &mut output,
        )?;
        if last != 0 {
            next += 1;
            join = &[b' ' as u16];
            output.extend_from_slice(&units[last..]);
        }
    }
    for &argument in &args[next..] {
        output.extend_from_slice(join);
        append_argument(c, options, &mut prepared, argument, &mut output)?;
        join = &[b' ' as u16];
    }
    Ok(output)
}

/// The format string's `%` specifiers, expanded into `output`. Returns where the copied text
/// stops, so the rest of the string (and the arguments after it) follow.
fn expand_template(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    units: &[u16],
    args: &[RootId],
    next: &mut usize,
    output: &mut Vec<u16>,
) -> Result<usize, RootedError> {
    let mut last = 0;
    let mut index = 0;
    while index + 1 < units.len() {
        if units[index] != PERCENT {
            index += 1;
            continue;
        }
        index += 1;
        let specifier = units[index];
        let expansion = specifier_expansion(c, options, prepared, specifier, args, next)?;
        match expansion {
            Expansion::Text(text) => {
                last = write_text(output, units, last, index, &text);
            }
            Expansion::Percent => {
                output.extend_from_slice(&units[last..index]);
                last = index + 1;
            }
            Expansion::Unknown => {}
        }
        index += 1;
    }
    Ok(last)
}

/// What a specifier expands to: the argument it consumes while arguments remain, otherwise only
/// `%%` is special and every other `%` is written as it is.
fn specifier_expansion(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    specifier: u16,
    args: &[RootId],
    next: &mut usize,
) -> Result<Expansion, RootedError> {
    if *next + 1 < args.len() {
        expand_specifier(c, options, prepared, specifier, args, next)
    } else if specifier == PERCENT {
        Ok(Expansion::Percent)
    } else {
        Ok(Expansion::Unknown)
    }
}

/// Writes the text a specifier at `index` expands to, after the copied text that ends before
/// its `%`. Returns where copying resumes.
fn write_text(
    output: &mut Vec<u16>,
    units: &[u16],
    last: usize,
    index: usize,
    text: &str,
) -> usize {
    if last != index - 1 {
        output.extend_from_slice(&units[last..index - 1]);
    }
    output.extend(text.encode_utf16());
    index + 1
}

/// The first argument, when it is a string: the format string.
fn leading_string(c: &Context<'_>, args: &[RootId]) -> Option<RootId> {
    args.first()
        .copied()
        .filter(|first| type_of(c, *first) == ValueType::String)
}

/// One specifier after `%`: the argument it takes, moved past by `next`, expands to text.
fn expand_specifier(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    specifier: u16,
    args: &[RootId],
    next: &mut usize,
) -> Result<Expansion, RootedError> {
    match u8::try_from(specifier).unwrap_or_default() {
        b'%' => Ok(Expansion::Percent),
        b's' | b'j' | b'd' | b'i' | b'f' | b'O' | b'o' | b'c' => {
            *next += 1;
            let argument = args[*next];
            expand_argument(c, options, prepared, specifier, argument).map(Expansion::Text)
        }
        _ => Ok(Expansion::Unknown),
    }
}

/// The text one specifier writes its argument as.
fn expand_argument(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    specifier: u16,
    argument: RootId,
) -> Result<String, RootedError> {
    match u8::try_from(specifier).unwrap_or_default() {
        b's' => string_specifier(c, options, prepared, argument),
        b'j' => json_text(c, argument),
        b'd' | b'i' | b'f' => number_specifier(c, options, prepared, specifier, argument),
        b'O' => {
            let options = prepared_options(c, options, prepared)?;
            inspect_value(c, argument, options)
        }
        b'o' => {
            let mut options = prepared_options(c, options, prepared)?;
            options.show_hidden = true;
            options.show_proxy = true;
            options.depth = Some(OBJECT_SPECIFIER_DEPTH);
            inspect_value(c, argument, options)
        }
        _ => Ok(String::new()),
    }
}

/// `%s`: numbers and bigints print as `inspect` would, an object whose conversion is built in
/// is inspected, and anything else is converted with `String()`.
fn string_specifier(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    argument: RootId,
) -> Result<String, RootedError> {
    match type_of(c, argument) {
        ValueType::Number | ValueType::BigInt => {
            let separator = prepared_options(c, options, prepared)?.numeric_separator;
            Ok(primitive_text(c, argument, separator)?.0)
        }
        ValueType::Object if has_built_in_to_string(c, argument)? => {
            let mut options = prepared_options(c, options, prepared)?;
            options.depth = Some(0.0);
            options.colors = false;
            options.stylize = Stylize::Plain;
            options.compact = Compact::Lines(STRING_SPECIFIER_COMPACT_LEVELS);
            inspect_value(c, argument, options)
        }
        _ => {
            let string = primordial(c, "String")?;
            let undefined = c.undefined();
            let text = c.call_rooted(string, undefined, &[argument])?;
            Ok(c.string_text(text)?.unwrap_or_default())
        }
    }
}

/// `%d`, `%i` and `%f`: the argument as a number, a bigint kept whole for `%d` and `%i`.
fn number_specifier(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    specifier: u16,
    argument: RootId,
) -> Result<String, RootedError> {
    match type_of(c, argument) {
        ValueType::BigInt if specifier != u16::from(b'f') => {
            let separator = prepared_options(c, options, prepared)?.numeric_separator;
            Ok(primitive_text(c, argument, separator)?.0)
        }
        ValueType::Symbol => Ok("NaN".to_owned()),
        _ => {
            let convert = match u8::try_from(specifier).unwrap_or_default() {
                b'd' => "Number",
                b'i' => "parseInt",
                _ => "parseFloat",
            };
            let undefined = c.undefined();
            let number = call_primordial(c, convert, undefined, &[argument])?;
            let separator = prepared_options(c, options, prepared)?.numeric_separator;
            number_text(c, number, separator)
        }
    }
}

/// A trailing argument: strings as they are, anything else inspected.
fn append_argument(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
    argument: RootId,
    output: &mut Vec<u16>,
) -> Result<(), RootedError> {
    if type_of(c, argument) == ValueType::String {
        output.extend(c.string_code_units(argument)?.unwrap_or_default());
    } else {
        let options = prepared_options(c, options, prepared)?;
        output.extend(inspect_value(c, argument, options)?.encode_utf16());
    }
    Ok(())
}

/// The options `formatWithOptions(options)` inspects with, prepared on first use.
fn prepared_options(
    c: &mut Context<'_>,
    options: Option<RootId>,
    prepared: &mut Option<Options>,
) -> Result<Options, RootedError> {
    if let Some(prepared) = prepared {
        return Ok(*prepared);
    }
    let mut base = Options::defaults(c)?;
    if let Some(options) = options {
        base.apply(c, options)?;
    }
    *prepared = Some(base);
    Ok(base)
}

/// `tryStringify`: `JSON.stringify`, or `[Circular]` for a circular structure.
fn json_text(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let undefined = c.undefined();
    match call_primordial(c, "jsonStringify", undefined, &[value]) {
        Ok(text) => {
            if type_of(c, text) == ValueType::Undefined {
                Ok("undefined".to_owned())
            } else {
                c.to_string(text)
            }
        }
        Err(error) => {
            let Some(exception) = error.exception else {
                return Err(error);
            };
            let message = get(c, exception, "message")?;
            let message = c.to_string(message)?;
            if message.contains("circular structure") {
                Ok("[Circular]".to_owned())
            } else {
                Err(error)
            }
        }
    }
}

/// `hasBuiltInToString`: whether `%s` inspects an object rather than calling its `toString`.
fn has_built_in_to_string(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    let mut value = value;
    if let Some((target, _)) = c.proxy_details_rooted(value)? {
        if type_of(c, target) == ValueType::Null {
            return Ok(true);
        }
        value = target;
    }
    let to_primitive = primordial(c, "toPrimitive")?;
    let to_string = c.string_rooted("toString");
    let primitive_function = c.get_property_rooted(value, to_primitive)?;
    let string_function = c.get_property_rooted(value, to_string)?;
    if !c.is_callable_rooted(string_function)? && !c.is_callable_rooted(primitive_function)? {
        return Ok(true);
    }
    if converts(c, value, to_string, to_primitive)? {
        return Ok(false);
    }
    let Some(holder) = converting_prototype(c, value, to_string, to_primitive)? else {
        return Ok(true);
    };
    constructor_is_built_in(c, holder)
}

/// Whether `holder` converts values itself: an own `toString` or `Symbol.toPrimitive`.
fn converts(
    c: &mut Context<'_>,
    holder: RootId,
    to_string: RootId,
    to_primitive: RootId,
) -> Result<bool, RootedError> {
    Ok(c.own_property_fields_rooted(holder, to_string)?.is_some()
        || c.own_property_fields_rooted(holder, to_primitive)?
            .is_some())
}

/// The first prototype above `value` that converts values, `None` when the chain ends first.
fn converting_prototype(
    c: &mut Context<'_>,
    value: RootId,
    to_string: RootId,
    to_primitive: RootId,
) -> Result<Option<RootId>, RootedError> {
    let mut pointer = value;
    loop {
        pointer = c.prototype_rooted(pointer)?;
        if type_of(c, pointer) == ValueType::Null {
            return Ok(None);
        }
        if converts(c, pointer, to_string, to_primitive)? {
            return Ok(Some(pointer));
        }
    }
}

/// Whether the holder's constructor is a built-in object.
fn constructor_is_built_in(c: &mut Context<'_>, holder: RootId) -> Result<bool, RootedError> {
    let constructor_key = c.string_rooted("constructor");
    let Some(constructor) = c
        .own_property_fields_rooted(holder, constructor_key)?
        .and_then(|fields| fields.value)
    else {
        return Ok(false);
    };
    if type_of(c, constructor) != ValueType::Function {
        return Ok(false);
    }
    let name = get(c, constructor, "name")?;
    let name = c.string_text(name)?.unwrap_or_default();
    Ok(BUILT_IN_OBJECTS.contains(&name.as_str()))
}

/// `util.inspect(value, opts)`.
pub(crate) fn inspect(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    let options = Options::from_arguments(c, args)?;
    let text = inspect_value(c, value, options)?;
    Ok(c.string_rooted(&text))
}

/// `util.format(...args)`.
pub(crate) fn format(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let units = format_with_options(c, None, args)?;
    Ok(c.string_units_rooted(&units))
}

/// `util.formatWithOptions(inspectOptions, ...args)`.
pub(crate) fn format_with_options_operation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = args.first().copied().unwrap_or_else(|| c.undefined());
    if !c.is_object_rooted(options)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            options,
            "inspectOptions",
            "Object",
        )?);
    }
    let units = format_with_options(c, Some(options), &args[1..])?;
    Ok(c.string_units_rooted(&units))
}

/// The `stylize` a custom inspector receives; its data says whether colors are on.
pub(crate) fn stylize_operation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let colors = c.host_function_data()?;
    let undefined = c.undefined();
    let text = args.first().copied().unwrap_or(undefined);
    let text = c.to_string(text)?;
    if !c.truthy_rooted(colors)? {
        return Ok(c.string_rooted(&text));
    }
    let style = args.get(1).copied().unwrap_or(undefined);
    let style = c.to_string(style)?;
    let styled = stylize_with_color(c, &text, &style)?;
    Ok(c.string_rooted(&styled))
}
