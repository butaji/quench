//! `node:querystring` in Rust (lib/querystring.js and internal/querystring.js), over
//! UTF-16 code units as the JavaScript implementation reads them.
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{arg, Context};
use quench_runtime::units::HEXADECIMAL_RADIX;
use quench_runtime::{RootId, RootedError, ValueType};

pub(crate) const PERCENT: u16 = b'%' as u16;
const PLUS: u16 = b'+' as u16;
const SPACE: u8 = b' ';
const DEFAULT_SEPARATOR: u16 = b'&' as u16;
const DEFAULT_EQUALS: u16 = b'=' as u16;
/// The argument positions of `querystring.stringify` and `parse`: separator, equals and options.
const SEPARATOR_ARGUMENT: usize = 1;
const EQUALS_ARGUMENT: usize = 2;
const OPTIONS_ARGUMENT: usize = 3;
/// A `%XX` escape: its `%` and two hex digits.
const ESCAPE_UNITS: usize = 3;
/// The offset of the second hex digit of a `%XX` escape from its `%`.
const LOW_DIGIT_OFFSET: usize = 2;
/// `parse`'s default `maxKeys`.
const DEFAULT_MAX_KEYS: f64 = 1000.0;
use quench_runtime::units::FIXED_EXPONENTIAL_FROM;
/// UTF-8 lead bytes and continuation masks `encodeStr` writes.
const CONTINUATION: u32 = 0x80;
const CONTINUATION_BITS: u32 = 0x3f;
const TWO_BYTE_LEAD: u32 = 0xc0;
const THREE_BYTE_LEAD: u32 = 0xe0;
const FOUR_BYTE_LEAD: u32 = 0xf0;
const ONE_BYTE_LIMIT: u16 = 0x80;
const TWO_BYTE_LIMIT: u16 = 0x800;
const SURROGATE_START: u16 = 0xd800;
const SURROGATE_END: u16 = 0xe000;
const SURROGATE_BITS: u32 = 0x3ff;
const SUPPLEMENTARY_START: u32 = 0x10000;
/// The code point bits that the second, third and fourth bytes of a UTF-8 sequence carry,
/// by how far down they sit.
const UTF8_SHIFT_1: u32 = 6;
const UTF8_SHIFT_2: u32 = 12;
const UTF8_SHIFT_3: u32 = 18;

/// The exports, in Node's order: (export, function name, operation, length).
const EXPORTS: &[(&str, &str, crate::host::shared_vm::MarkedOperation, f64)] = &[
    (
        "unescapeBuffer",
        "unescapeBuffer",
        crate::host::shared_vm::marked_operation!("querystringUnescapeBuffer"),
        2.0,
    ),
    (
        "unescape",
        "qsUnescape",
        crate::host::shared_vm::marked_operation!("querystringUnescape"),
        2.0,
    ),
    (
        "escape",
        "qsEscape",
        crate::host::shared_vm::marked_operation!("querystringEscape"),
        1.0,
    ),
    (
        "stringify",
        "stringify",
        crate::host::shared_vm::marked_operation!("querystringStringify"),
        4.0,
    ),
    (
        "encode",
        "stringify",
        crate::host::shared_vm::marked_operation!("querystringStringify"),
        4.0,
    ),
    (
        "parse",
        "parse",
        crate::host::shared_vm::marked_operation!("querystringParse"),
        4.0,
    ),
    (
        "decode",
        "parse",
        crate::host::shared_vm::marked_operation!("querystringParse"),
        4.0,
    ),
];

/// `noEscape`: the characters `querystring.escape` keeps.
fn unreserved(unit: u16) -> bool {
    u8::try_from(unit)
        .is_ok_and(|byte| byte.is_ascii_alphanumeric() || b"!'()*-._~".contains(&byte))
}

fn hex_value(unit: u16) -> Option<u8> {
    u8::try_from(unit)
        .ok()
        .and_then(|byte| (byte as char).to_digit(HEXADECIMAL_RADIX))
        .map(|digit| digit as u8)
}

/// `node:querystring`. Its functions share data (`Codecs`): the module and its own codecs.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    let data = c.array_rooted(&[module])?;
    let mut created: Vec<(quench_runtime::HostFunctionId, RootId)> = Vec::new();
    for &(export, name, operation, length) in EXPORTS {
        let operation_name = operation.id();
        let function = match created
            .iter()
            .find(|(existing, _)| *existing == operation_name)
        {
            Some(&(_, function)) => function,
            None => {
                let function = c.host_function_named_with_data(operation_name, name, data)?;
                let key = c.string_rooted("length");
                let length = c.number(length);
                install_members(
                    c,
                    function,
                    &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                    Attrs::CONFIGURABLE,
                    &[length],
                )?;
                created.push((operation_name, function));
                function
            }
        };
        let key = c.string_rooted(export);
        install_members(
            c,
            module,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[function],
        )?;
    }
    for (slot, export) in [(DATA_ESCAPE, "escape"), (DATA_UNESCAPE, "unescape")] {
        let function = c.get_named_property_rooted(module, export)?;
        let key = c.string_rooted(slot);
        c.set_property_rooted(data, key, function, data)?;
    }
    Ok(module)
}

use crate::modules::util_shared_vm::type_of_value as type_of;

/// Appends `byte` as a `%XX` escape.
fn push_percent_byte(output: &mut Vec<u16>, byte: u32) {
    output.extend(format!("%{byte:02X}").encode_utf16());
}

/// Appends the four UTF-8 bytes of the surrogate pair `high low`.
fn push_surrogate_pair(output: &mut Vec<u16>, high: u16, low: u16) {
    let low = u32::from(low) & SURROGATE_BITS;
    let point = SUPPLEMENTARY_START
        + (((u32::from(high) & SURROGATE_BITS) << SURROGATE_BITS.count_ones()) | low);
    push_percent_byte(output, FOUR_BYTE_LEAD | (point >> UTF8_SHIFT_3));
    push_percent_byte(
        output,
        CONTINUATION | ((point >> UTF8_SHIFT_2) & CONTINUATION_BITS),
    );
    push_percent_byte(
        output,
        CONTINUATION | ((point >> UTF8_SHIFT_1) & CONTINUATION_BITS),
    );
    push_percent_byte(output, CONTINUATION | (point & CONTINUATION_BITS));
}

/// `encodeStr(str, noEscape, hexTable)`: percent-encodes UTF-8, failing on a lone
/// surrogate at the end of the string.
pub(crate) fn encode_units(units: &[u16], keep: fn(u16) -> bool) -> Option<Vec<u16>> {
    let mut output = Vec::with_capacity(units.len());
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        let code = u32::from(unit);
        if unit < ONE_BYTE_LIMIT {
            if keep(unit) {
                output.push(unit);
            } else {
                push_percent_byte(&mut output, code);
            }
        } else if unit < TWO_BYTE_LIMIT {
            push_percent_byte(&mut output, TWO_BYTE_LEAD | (code >> UTF8_SHIFT_1));
            push_percent_byte(&mut output, CONTINUATION | (code & CONTINUATION_BITS));
        } else if !(SURROGATE_START..SURROGATE_END).contains(&unit) {
            push_percent_byte(&mut output, THREE_BYTE_LEAD | (code >> UTF8_SHIFT_2));
            push_percent_byte(
                &mut output,
                CONTINUATION | ((code >> UTF8_SHIFT_1) & CONTINUATION_BITS),
            );
            push_percent_byte(&mut output, CONTINUATION | (code & CONTINUATION_BITS));
        } else {
            index += 1;
            push_surrogate_pair(&mut output, unit, *units.get(index)?);
        }
        index += 1;
    }
    Some(output)
}

/// `ERR_INVALID_URI`.
fn invalid_uri(c: &mut Context<'_>) -> Result<RootedError, RootedError> {
    let global = c.global_root()?;
    let class = c.get_named_property_rooted(global, "URIError")?;
    let message = c.string_rooted("URI malformed");
    let error = c.construct_rooted(class, class, &[message])?;
    let code = c.string_rooted(crate::modules::codes::INVALID_URI.as_str());
    c.assign_named_property_rooted(error, "code", code)?;
    Ok(c.throw(error))
}

/// `querystring.escape(str)`.
pub(crate) fn escape(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let units = c.to_string_code_units(value)?;
    match encode_units(&units, unreserved) {
        Some(encoded) => Ok(c.string_units_rooted(&encoded)),
        None => Err(invalid_uri(c)?),
    }
}

/// `unescapeBuffer`'s bytes: `%XX` decoded, `+` a space with `decode_spaces`, every other
/// unit truncated to its low byte; and whether any escape was decoded.
fn unescape_bytes(units: &[u16], decode_spaces: bool) -> (Vec<u8>, bool) {
    let mut output = Vec::with_capacity(units.len());
    let mut decoded = false;
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        if unit == PLUS && decode_spaces {
            output.push(SPACE);
            index += 1;
            continue;
        }
        if unit == PERCENT && index + LOW_DIGIT_OFFSET < units.len() {
            match (
                hex_value(units[index + 1]),
                hex_value(units[index + LOW_DIGIT_OFFSET]),
            ) {
                (Some(high), Some(low)) => {
                    output.push(high * HEXADECIMAL_RADIX as u8 + low);
                    decoded = true;
                    index += ESCAPE_UNITS;
                }
                _ => {
                    output.push(PERCENT as u8);
                    index += 1;
                }
            }
            continue;
        }
        output.push(unit as u8);
        index += 1;
    }
    (output, decoded)
}

/// `querystring.unescapeBuffer(s, decodeSpaces)`.
pub(crate) fn unescape_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let decode_spaces = arg(c, args, 1);
    let decode_spaces = c.truthy_rooted(decode_spaces)?;
    let units = c.to_string_code_units(value)?;
    let (bytes, _) = unescape_bytes(&units, decode_spaces);
    super::buffer_shared_vm::from_vec(c, bytes)
}

/// `qsUnescape`: `decodeURIComponent`, or `unescapeBuffer(s).toString()` when it throws.
fn unescape_units(
    c: &mut Context<'_>,
    value: RootId,
    decode_spaces: bool,
) -> Result<Vec<u16>, RootedError> {
    let global = c.global_root()?;
    let decode = c.get_named_property_rooted(global, "decodeURIComponent")?;
    let undefined = c.undefined();
    if let Ok(decoded) = c.call_rooted(decode, undefined, &[value]) {
        return c.to_string_code_units(decoded);
    }
    let units = c.to_string_code_units(value)?;
    let (bytes, _) = unescape_bytes(&units, decode_spaces);
    Ok(super::buffer_codec::decode_units(&bytes, "utf8"))
}

/// `querystring.unescape(s, decodeSpaces)`.
pub(crate) fn unescape(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let decode_spaces = arg(c, args, 1);
    let decode_spaces = c.truthy_rooted(decode_spaces)?;
    let units = unescape_units(c, value, decode_spaces)?;
    Ok(c.string_units_rooted(&units))
}

/// The module and its own `escape` and `unescape` functions: `stringify` and `parse` read
/// the module's current exports at call time, as Node's do, and take Node's own codecs'
/// direct paths while those are still its exports.
struct Codecs {
    module: RootId,
    escape: RootId,
    unescape: RootId,
}

/// Slots of the functions' shared data.
const DATA_MODULE: &str = "0";
const DATA_ESCAPE: &str = "1";
const DATA_UNESCAPE: &str = "2";

fn codecs(c: &mut Context<'_>) -> Result<Codecs, RootedError> {
    let data = c.host_function_data()?;
    Ok(Codecs {
        module: c.get_named_property_rooted(data, DATA_MODULE)?,
        escape: c.get_named_property_rooted(data, DATA_ESCAPE)?,
        unescape: c.get_named_property_rooted(data, DATA_UNESCAPE)?,
    })
}

/// `encodeStringified` with Node's escape (`None`), or `encodeStringifiedCustom`.
fn stringify_value(
    c: &mut Context<'_>,
    value: RootId,
    encoder: Option<RootId>,
) -> Result<Vec<u16>, RootedError> {
    let finite_number = type_of(c, value) == ValueType::Number && c.to_number(value)?.is_finite();
    match encoder {
        None => stringify_escaped(c, value, finite_number),
        Some(encoder) => stringify_custom(c, value, finite_number, encoder),
    }
}

/// `encodeStringified` with Node's own `escape`: a number below the exponent-notation threshold
/// is written as it is.
fn stringify_escaped(
    c: &mut Context<'_>,
    value: RootId,
    finite_number: bool,
) -> Result<Vec<u16>, RootedError> {
    let text = match type_of(c, value) {
        ValueType::String => c.string_code_units(value)?.unwrap_or_default(),
        ValueType::Number if finite_number => {
            let text = c.to_string_code_units(value)?;
            // From this magnitude the text is in exponent notation, whose `+` must be escaped.
            if c.to_number(value)?.abs() < FIXED_EXPONENTIAL_FROM {
                return Ok(text);
            }
            text
        }
        ValueType::BigInt | ValueType::Boolean => return c.to_string_code_units(value),
        ValueType::Undefined
        | ValueType::Null
        | ValueType::Number
        | ValueType::Symbol
        | ValueType::Object
        | ValueType::Function => return Ok(Vec::new()),
    };
    match encode_units(&text, unreserved) {
        Some(encoded) => Ok(encoded),
        None => Err(invalid_uri(c)?),
    }
}

/// `encodeStringifiedCustom`: the custom encoder applied to the value's primitive.
fn stringify_custom(
    c: &mut Context<'_>,
    value: RootId,
    finite_number: bool,
    encoder: RootId,
) -> Result<Vec<u16>, RootedError> {
    let primitive = match type_of(c, value) {
        ValueType::String => value,
        ValueType::Number if finite_number => text_root(c, value)?,
        ValueType::BigInt | ValueType::Boolean => text_root(c, value)?,
        ValueType::Undefined
        | ValueType::Null
        | ValueType::Number
        | ValueType::Symbol
        | ValueType::Object
        | ValueType::Function => c.string_rooted(""),
    };
    let undefined = c.undefined();
    let encoded = c.call_rooted(encoder, undefined, &[primitive])?;
    c.to_string_code_units(encoded)
}

/// The value's string conversion as a rooted string.
fn text_root(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let text = c.to_string_code_units(value)?;
    Ok(c.string_units_rooted(&text))
}

/// A separator argument: its code units, or the default when it is falsy.
fn separator(
    c: &mut Context<'_>,
    args: &[RootId],
    index: usize,
    default: u16,
) -> Result<Vec<u16>, RootedError> {
    let value = arg(c, args, index);
    if c.truthy_rooted(value)? {
        c.to_string_code_units(value)
    } else {
        Ok(vec![default])
    }
}

/// The encoder `stringify` applies to keys and values: `None` when it is Node's own `escape`.
fn stringify_encoder(
    c: &mut Context<'_>,
    options: RootId,
    codecs: &Codecs,
) -> Result<Option<RootId>, RootedError> {
    let mut encoder = c.get_named_property_rooted(codecs.module, "escape")?;
    if c.truthy_rooted(options)? {
        let custom = c.get_named_property_rooted(options, "encodeURIComponent")?;
        if c.is_callable_rooted(custom)? {
            encoder = custom;
        }
    }
    Ok((!c.strict_equal_rooted(encoder, codecs.escape)?).then_some(encoder))
}

/// Appends each own enumerable property's `key=` prefix and its value's fields to `fields`.
fn push_entries(
    c: &mut Context<'_>,
    object: RootId,
    encoder: Option<RootId>,
    separator_units: &[u16],
    equals_units: &[u16],
    fields: &mut Vec<u16>,
) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(object, false, true)? {
        let value = c.get_property_rooted(object, key)?;
        let mut prefix = stringify_value(c, key, encoder)?;
        prefix.extend_from_slice(equals_units);
        push_value_fields(c, value, encoder, &prefix, separator_units, fields)?;
    }
    Ok(())
}

/// Appends a property's fields: one for a scalar value, one per item of an array (none when it
/// is empty), each after `prefix`.
fn push_value_fields(
    c: &mut Context<'_>,
    value: RootId,
    encoder: Option<RootId>,
    prefix: &[u16],
    separator_units: &[u16],
    fields: &mut Vec<u16>,
) -> Result<(), RootedError> {
    if !c.is_array_rooted(value)? {
        start_field(fields, separator_units);
        fields.extend_from_slice(prefix);
        fields.extend(stringify_value(c, value, encoder)?);
        return Ok(());
    }
    let items = c.array_like_values_rooted(value)?;
    if items.is_empty() {
        return Ok(());
    }
    start_field(fields, separator_units);
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            fields.extend_from_slice(separator_units);
        }
        fields.extend_from_slice(prefix);
        fields.extend(stringify_value(c, item, encoder)?);
    }
    Ok(())
}

/// Starts a field, separated from the fields before it.
fn start_field(fields: &mut Vec<u16>, separator_units: &[u16]) {
    if !fields.is_empty() {
        fields.extend_from_slice(separator_units);
    }
}

/// `querystring.stringify(obj, sep, eq, options)`.
pub(crate) fn stringify(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let object = arg(c, args, 0);
    let separator_units = separator(c, args, SEPARATOR_ARGUMENT, DEFAULT_SEPARATOR)?;
    let equals_units = separator(c, args, EQUALS_ARGUMENT, DEFAULT_EQUALS)?;
    let options = arg(c, args, OPTIONS_ARGUMENT);
    let codecs = codecs(c)?;
    let encoder = stringify_encoder(c, options, &codecs)?;
    if type_of(c, object) != ValueType::Object {
        return Ok(c.string_rooted(""));
    }
    let mut fields: Vec<u16> = Vec::new();
    push_entries(
        c,
        object,
        encoder,
        &separator_units,
        &equals_units,
        &mut fields,
    )?;
    Ok(c.string_units_rooted(&fields))
}

#[path = "querystring_shared_vm/scan.rs"]
mod scan;
pub(crate) use scan::parse;
