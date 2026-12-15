//! Native UTF-8 operations used by Node's encoding algorithms.
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, install_members,
};
use crate::modules::js::{Context, THIRD_ARGUMENT, get, node_state};
use quench_runtime::{BuiltinData, RootId, RootedError};
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    const CACHE_KEY: &str = "\0binding:encoding";
    let shared = node_state(c);
    if let Some(value) = shared.borrow().apis.builtin_cache.get(CACHE_KEY).copied() {
        return Ok(value);
    }
    let binding = c.with_startup_intrinsics(build_binding)?;
    let retained = c.retain(binding)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE_KEY.to_owned(), retained);
    Ok(binding)
}

/// The counts an `encodeIntoResults` array holds: the code units read and the bytes written.
const ENCODE_INTO_RESULTS_LENGTH: f64 = 2.0;
/// The most UTF-8 bytes one UTF-16 code unit becomes: a BMP unit's three.
const MAX_UTF8_BYTES_PER_UNIT: usize = 3;
/// The byte order mark a UTF-8 decode strips unless `ignoreBOM` is set (WHATWG Encoding).
const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];

fn build_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let u32 = get(c, global, "Uint32Array")?;
    let length = c.number(ENCODE_INTO_RESULTS_LENGTH);
    let results = c.construct_rooted(u32, u32, &[length])?;
    let u8 = get(c, global, "Uint8Array")?;
    let prototype = get(c, u8, "prototype")?;
    let typed = c.prototype_rooted(prototype)?;
    let set = get(c, typed, "set")?;
    let key = c.string_rooted("length");
    let descriptor = c.own_property_descriptor_rooted(typed, key)?;
    let length = get(c, descriptor, "get")?;
    let data = c.object_rooted()?;
    let data_members = [
        Member::Data(Key::Name("set"), DataValue::Capture(0)),
        Member::Data(Key::Name("length"), DataValue::Capture(1)),
        Member::Data(Key::Name("results"), DataValue::Capture(2)),
    ];
    install_members(c, data, &data_members, Attrs::ENUMERABLE, &[set, length, results])?;
    let binding = c.object_rooted()?;
    let encode_into = Member::Data(Key::Name("encodeIntoResults"), DataValue::Capture(0));
    install_members(c, binding, &[encode_into], Attrs::ENUMERABLE, &[results])?;
    define_operations(c, binding, data)?;
    Ok(binding)
}

fn define_operations(
    c: &mut Context<'_>,
    binding: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let mut members = Vec::with_capacity(OPERATIONS.len());
    let mut functions = Vec::with_capacity(OPERATIONS.len());
    for (name, operation) in OPERATIONS {
        let function = c.host_function_with_data(operation.id(), data)?;
        let function_name = c.string_rooted(name);
        let name_member = Member::Data(Key::Name("name"), DataValue::Capture(0));
        install_members(c, function, &[name_member], Attrs::CONFIGURABLE, &[function_name])?;
        members.push(Member::Data(Key::Name(name), DataValue::Capture(functions.len())));
        functions.push(function);
    }
    install_members(c, binding, &members, Attrs::ENUMERABLE, &functions)
}

/// The binding's operations, each named by its property.
const OPERATIONS: [(&str, MarkedOperation); 5] = [
    ("encodeUtf8String", marked_operation!("encodingUtf8")),
    ("encodeInto", marked_operation!("encodingInto")),
    ("decodeUTF8", marked_operation!("encodingDecodeUtf8")),
    ("toASCII", marked_operation!("encodingToAscii")),
    ("toUnicode", marked_operation!("encodingToUnicode")),
];


pub(crate) fn encode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let units = c
        .string_code_units(args[0])?
        .ok_or_else(|| RootedError::host("UTF-8 input must be a string"))?;
    c.uint8_array_rooted(String::from_utf16_lossy(&units).as_bytes())
}
pub(crate) fn encode_into(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let units = c
        .string_code_units(args[0])?
        .ok_or_else(|| RootedError::host("UTF-8 input must be a string"))?;
    let data = c.host_function_data()?;
    let length = get(c, data, "length")?;
    let length = c.call_rooted(length, args[1], &[])?;
    let capacity = c.to_number(length)? as usize;
    let mut bytes =
        Vec::with_capacity(capacity.min(units.len().saturating_mul(MAX_UTF8_BYTES_PER_UNIT)));
    let mut read = 0;
    for decoded in char::decode_utf16(units.iter().copied()) {
        let valid = decoded.is_ok();
        let character = decoded.unwrap_or(char::REPLACEMENT_CHARACTER);
        if character.len_utf8() > capacity - bytes.len() {
            break;
        }
        let mut encoded = [0; char::MAX_LEN_UTF8];
        bytes.extend_from_slice(character.encode_utf8(&mut encoded).as_bytes());
        read += if valid { character.len_utf16() } else { 1 };
    }
    // An empty/detached destination must not invoke TypedArray.set.
    if !bytes.is_empty() {
        let source = c.uint8_array_rooted(&bytes)?;
        let set = get(c, data, "set")?;
        c.call_rooted(set, args[1], &[source])?;
    }
    let results = get(c, data, "results")?;
    for (index, count) in [("0", read), ("1", bytes.len())] {
        let key = c.string_rooted(index);
        let value = c.number(count as f64);
        c.set_property_rooted(results, key, value, results)?;
    }
    Ok(c.undefined())
}
pub(crate) fn decode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(BuiltinData::Bytes { bytes, .. }) = c.builtin_data_rooted(args[0])? else {
        let error = c.type_error_rooted("The \"list\" argument must be an instance of SharedArrayBuffer, ArrayBuffer or ArrayBufferView.")?;
        super::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?;
        return Err(c.throw(error));
    };
    let is_true = |c: &Context<'_>, index| {
        args.get(index)
            .and_then(|value| c.rooted_value(*value))
            .is_some_and(|v| v.as_bool() == Some(true))
    };
    let ignore_bom = is_true(c, 1);
    let fatal = is_true(c, THIRD_ARGUMENT);
    let bytes = if !ignore_bom {
        bytes.strip_prefix(&UTF8_BOM).unwrap_or(&bytes)
    } else {
        &bytes
    };
    let text = if fatal {
        match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            Err(_) => return Err(invalid_utf8_error(c)?),
        }
    } else {
        String::from_utf8_lossy(bytes)
    };
    Ok(c.string_rooted(&text))
}

/// The `ERR_ENCODING_INVALID_ENCODED_DATA` TypeError thrown by a fatal UTF-8 decode.
fn invalid_utf8_error(c: &mut Context<'_>) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted("The encoded data was not valid for encoding utf-8")?;
    super::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::ENCODING_INVALID_ENCODED_DATA,
    )?;
    Ok(c.throw(error))
}

/// `toASCII(domain)`: UTS #46 ToASCII, or the empty string on failure (`ada::idna::to_ascii`).
pub(crate) fn to_ascii(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = match args.first() {
        Some(value) => c.to_string(*value)?,
        None => String::new(),
    };
    let ascii = idna::domain_to_ascii(&input).unwrap_or_default();
    Ok(c.string_rooted(&ascii))
}

/// `toUnicode(domain)`: UTS #46 ToUnicode (`ada::idna::to_unicode`).
pub(crate) fn to_unicode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = match args.first() {
        Some(value) => c.to_string(*value)?,
        None => String::new(),
    };
    Ok(c.string_rooted(&idna::domain_to_unicode(&input).0))
}
