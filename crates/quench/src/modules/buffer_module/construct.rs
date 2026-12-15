//! Buffer construction: `Buffer.from`'s value conversions, the filled and unsafe allocators,
//! `Buffer.of`, and the deprecation warning `Buffer()` raises.
use super::transfer::fill_buffer;
use super::*;
use crate::modules::js::node_state;

/// `showFlaggedDeprecation`: `Buffer()` warns once (DEP0005), unless its caller runs from
/// node_modules without `--pending-deprecation`.
pub(super) fn show_flagged_deprecation(c: &mut Context<'_>) -> Result<(), RootedError> {
    let pending = node_state(c)
        .borrow()
        .config
        .cli
        .enabled("--pending-deprecation");
    if !pending {
        let frames = c.number(DEPRECATION_FRAMES);
        let undefined = c.undefined();
        let inside =
            crate::modules::util_shared_vm::is_inside_node_modules(c, undefined, &[frames])?;
        if c.truthy_rooted(inside)? {
            return Ok(());
        }
    }
    let undefined = c.undefined();
    crate::modules::fs_shared_vm::emit_deprecation(c, DEPRECATION.0, DEPRECATION.1, undefined)
}

/// `new FastBuffer(bufferOrLength, byteOffset, length)`: a Buffer made as `Uint8Array` makes
/// a view.
pub(crate) fn fast_constructor(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    construct_view(c, args)
}

/// `from(value, second, third)`: the conversions `Buffer.from` and the `Buffer` constructor
/// make, by the kind of `value`.
pub(super) fn from(
    c: &mut Context<'_>,
    value: RootId,
    second: RootId,
    third: RootId,
) -> Result<RootId, RootedError> {
    if c.string_text(value)?.is_some() {
        return from_string(c, value, second);
    }
    if c.is_object_rooted(value)? {
        if let Some(buffer) = from_object_value(c, value, second, third)? {
            return Ok(buffer);
        }
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            value,
            "first argument",
            "of type string or an instance of Buffer, ArrayBuffer, or Array or an Array-like Object",
        )?,
    )
}

/// `from` of an object: an ArrayBuffer, a `valueOf` or `Symbol.toPrimitive` result that is a
/// string, or an array-like; `None` when the object converts to nothing.
fn from_object_value(
    c: &mut Context<'_>,
    value: RootId,
    second: RootId,
    third: RootId,
) -> Result<Option<RootId>, RootedError> {
    if c.has_builtin_brand_rooted(value, BuiltinBrand::AnyArrayBuffer)? {
        return from_array_buffer(c, value, second, third).map(Some);
    }
    if let Some(primitive) = value_of_replacement(c, value)? {
        return from(c, primitive, second, third).map(Some);
    }
    if let Some(buffer) = from_object(c, value)? {
        return Ok(Some(buffer));
    }
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let to_primitive = get(c, symbol, "toPrimitive")?;
    let method = c.get_property_rooted(value, to_primitive)?;
    if c.is_callable_rooted(method)? {
        let hint = c.string_rooted("string");
        let primitive = c.call_rooted(method, value, &[hint])?;
        if crate::modules::js::is_string(c, primitive) {
            return from_string(c, primitive, second).map(Some);
        }
    }
    Ok(None)
}

/// The primitive `value.valueOf()` returns when it is a different string or object.
fn value_of_replacement(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    let value_of = get(c, value, "valueOf")?;
    if !c.is_callable_rooted(value_of)? {
        return Ok(None);
    }
    let primitive = c.call_rooted(value_of, value, &[])?;
    let replaced = !c
        .rooted_value(primitive)
        .is_some_and(|value| value.is_undefined() || value.is_null())
        && !c.strict_equal_rooted(primitive, value)?
        && (crate::modules::js::is_string(c, primitive) || c.is_object_rooted(primitive)?);
    Ok(replaced.then_some(primitive))
}

/// `fromString(string, encoding)`.
fn from_string(
    c: &mut Context<'_>,
    string: RootId,
    encoding: RootId,
) -> Result<RootId, RootedError> {
    let encoding = if c
        .string_text(encoding)?
        .is_some_and(|name| !name.is_empty())
    {
        required_encoding(c, encoding)?
    } else {
        DEFAULT_ENCODING
    };
    // UTF-8 takes the string's own UTF-8 form in one copy; other encodings read its code units.
    let bytes = if encoding == DEFAULT_ENCODING {
        c.string_utf8(string)?.unwrap_or_default()
    } else {
        let units = c.string_code_units(string)?.unwrap_or_default();
        codec::encode_units(&units, encoding)
    };
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

/// `fromArrayBuffer(buffer, byteOffset, length)`: a view sharing the buffer's memory.
fn from_array_buffer(
    c: &mut Context<'_>,
    buffer: RootId,
    offset: RootId,
    length: RootId,
) -> Result<RootId, RootedError> {
    let byte_length = length_of(c, buffer) as f64;
    let offset = if is_undefined(c, offset) {
        0.0
    } else {
        let offset = c.to_number(offset)?;
        if offset.is_nan() {
            0.0
        } else {
            offset
        }
    };
    let maximum = byte_length - offset;
    if maximum < 0.0 {
        return Err(out_of_bounds(c, Some("offset"))?);
    }
    // An omitted length stays omitted: the view then tracks a resizable buffer's length.
    let length = if is_undefined(c, length) {
        length
    } else {
        let length = c.to_number(length)?;
        if length > maximum {
            return Err(out_of_bounds(c, Some("length"))?);
        }
        c.number(length.max(0.0))
    };
    let offset = c.number(offset);
    construct_view(c, &[buffer, offset, length])
}

/// `fromObject(obj)`: an array-like or a `{ type: 'Buffer', data }` record, copied.
fn from_object(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    if is_uint8_array(c, value)? {
        let bytes = c.view_bytes_rooted(value).unwrap_or_default();
        return crate::modules::buffer_shared_vm::from_vec(c, bytes).map(Some);
    }
    let length = get(c, value, "length")?;
    let backing = get(c, value, "buffer")?;
    if !is_undefined(c, length)
        || c.has_builtin_brand_rooted(backing, BuiltinBrand::AnyArrayBuffer)?
    {
        if number_option(c, length).is_none() {
            return zeroed(c, 0).map(Some);
        }
        return from_array_like(c, value).map(Some);
    }
    let kind = get(c, value, "type")?;
    let data = get(c, value, "data")?;
    if c.string_text(kind)?.as_deref() == Some("Buffer") && c.is_array_rooted(data)? {
        return from_array_like(c, data).map(Some);
    }
    Ok(None)
}

/// `fromArrayLike(obj)`: each element converted as a `Uint8Array` stores it.
fn from_array_like(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let values = c.array_like_values_rooted(value)?;
    let array = c.array_rooted(&values)?;
    construct_view(c, &[array])
}

/// The filled allocation of `Buffer.alloc`: zeroes, then `fill_value` in `encoding` when it
/// is a non-zero value.
pub(super) fn alloc_filled(
    c: &mut Context<'_>,
    size: usize,
    fill_value: RootId,
    encoding: RootId,
) -> Result<RootId, RootedError> {
    let buffer = zeroed(c, size)?;
    let zero = number_option(c, fill_value) == Some(0.0);
    if !is_undefined(c, fill_value) && !zero && size > 0 {
        let (start, end) = (c.number(0.0), c.number(size as f64));
        fill_buffer(c, buffer, fill_value, start, end, encoding, false)?;
    }
    Ok(buffer)
}

/// `Buffer.allocUnsafe(size)` and `Buffer.allocUnsafeSlow(size)`: their contents are
/// unspecified; these are zero-filled.
pub(crate) fn alloc_unsafe(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let size = arg(c, args, 0);
    let size = validate_size(c, size)?;
    zeroed(c, size)
}

/// `Buffer.of(...items)`.
pub(crate) fn of(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let array = c.array_rooted(args)?;
    construct_view(c, &[array])
}
