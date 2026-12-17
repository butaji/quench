//! Buffer predicates and whole-buffer queries: `isBuffer`, `isEncoding`, `byteLength`,
//! `Buffer.compare`, `Buffer.concat` and `buf.equals`.
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;

/// A UTF-16 code unit's byte width in a `utf16le` string.
const UTF16_UNIT_BYTES: usize = std::mem::size_of::<u16>();
/// The bytes a base64 group of `BASE64_GROUP_CHARS` characters decodes to.
const BASE64_GROUP_BYTES: usize = 3;
const BASE64_GROUP_CHARS: usize = 4;

/// `Buffer.isBuffer(value)`: whether `Buffer.prototype` is on its prototype chain.
pub(crate) fn is_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let result = is_buffer_value(c, value)?;
    Ok(c.boolean(result))
}

pub(super) fn is_buffer_value(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    let Classes { prototype, .. } = classes(c)?;
    let mut current = c.prototype_rooted(value)?;
    while c.is_object_rooted(current)? {
        if c.strict_equal_rooted(current, prototype)? {
            return Ok(true);
        }
        current = c.prototype_rooted(current)?;
    }
    Ok(false)
}

/// `Buffer.isEncoding(encoding)`.
pub(crate) fn is_encoding(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let encoding = arg(c, args, 0);
    let known = c
        .string_text(encoding)?
        .is_some_and(|name| !name.is_empty() && codec::canonical_encoding(&name).is_some());
    Ok(c.boolean(known))
}

/// `base64ByteLength(str, bytes)`.
fn base64_byte_length(units: &[u16]) -> usize {
    const PADDING: u16 = b'=' as u16;
    let mut bytes = units.len();
    if bytes > 0 && units[bytes - 1] == PADDING {
        bytes -= 1;
    }
    if bytes > 1 && units[bytes - 1] == PADDING {
        bytes -= 1;
    }
    (bytes * BASE64_GROUP_BYTES) / BASE64_GROUP_CHARS
}

/// `Buffer.byteLength(string[, encoding])`, reading the string in place (only base64 copies units).
pub(crate) fn byte_length(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let string = arg(c, args, 0);
    let Some(units) = c.string_units_within(string, u16::MAX)? else {
        return view_byte_length(c, string);
    };
    let encoding = arg(c, args, 1);
    let length = encoded_byte_length(c, string, units, encoding)?;
    Ok(c.number(length as f64))
}

/// The byte length of a view or ArrayBuffer argument; any other value is a type error.
fn view_byte_length(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    if c.has_builtin_brand_rooted(value, BuiltinBrand::ArrayBufferView)?
        || c.has_builtin_brand_rooted(value, BuiltinBrand::AnyArrayBuffer)?
    {
        let length = length_of(c, value);
        return Ok(c.number(length as f64));
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            value,
            "string",
            "of type string or an instance of Buffer or ArrayBuffer",
        )?,
    )
}

/// The bytes `string` takes in `encoding`, given its UTF-16 length `units`.
fn encoded_byte_length(
    c: &mut Context<'_>,
    string: RootId,
    units: usize,
    encoding: RootId,
) -> Result<usize, RootedError> {
    Ok(
        match encoding_of(c, encoding)?.unwrap_or(DEFAULT_ENCODING) {
            "utf16le" => units * UTF16_UNIT_BYTES,
            "latin1" | "ascii" => units,
            "hex" => units >> 1,
            "base64" | "base64url" => {
                base64_byte_length(&c.string_code_units(string)?.unwrap_or_default())
            }
            _ => c.string_utf8_length(string)?.unwrap_or_default(),
        },
    )
}

/// `Buffer.compare(buf1, buf2)`.
pub(crate) fn static_compare(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (first, second) = (arg(c, args, 0), arg(c, args, 1));
    ensure_built(is_uint8_array(c, first)?, || not_a_buffer(c, first, "buf1"))?;
    ensure_built(is_uint8_array(c, second)?, || {
        not_a_buffer(c, second, "buf2")
    })?;
    let missing = c.undefined();
    binding::compare(c, missing, &[first, second])
}

/// `Buffer.concat(list[, totalLength])`.
pub(crate) fn concat(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let list = arg(c, args, 0);
    let parts = concat_parts(c, list)?;
    if parts.is_empty() {
        return zeroed(c, 0);
    }
    let total = arg(c, args, 1);
    let total = concat_total(c, total, &parts)?;
    let mut bytes = Vec::with_capacity(total);
    for part in parts {
        let room = total - bytes.len();
        c.with_view_bytes_rooted(part, |part| {
            bytes.extend_from_slice(&part[..part.len().min(room)]);
        });
    }
    bytes.resize(total, 0);
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

/// The Uint8Array of each buffer in a `Buffer.concat` list, read in place later.
fn concat_parts(c: &mut Context<'_>, list: RootId) -> Result<Vec<RootId>, RootedError> {
    ensure_built(c.is_array_rooted(list)?, || {
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            list,
            "list",
            "an instance of Array",
        )
    })?;
    let items = c.array_like_values_rooted(list)?;
    let mut parts = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        ensure_built(is_uint8_array(c, *item)?, || {
            not_a_buffer(c, *item, &format!("list[{index}]"))
        })?;
        parts.push(*item);
    }
    Ok(parts)
}

/// The length `Buffer.concat` makes: `totalLength` when given, else the parts' total.
fn concat_total(
    c: &mut Context<'_>,
    total: RootId,
    parts: &[RootId],
) -> Result<usize, RootedError> {
    if is_undefined(c, total) {
        Ok(parts.iter().map(|part| view_len(c, *part)).sum())
    } else {
        validate_offset(c, total, "length", MAX_LENGTH)
    }
}

/// The byte length of a view validated as a Uint8Array.
fn view_len(c: &Context<'_>, view: RootId) -> usize {
    c.with_view_bytes_rooted(view, <[u8]>::len)
        .unwrap_or_default()
}

/// Whether two views hold the same bytes, compared in place; an absent view reads as empty.
fn view_bytes_equal(c: &Context<'_>, left: RootId, right: RootId) -> bool {
    c.with_view_bytes_rooted(left, |left| {
        c.with_view_bytes_rooted(right, |right| left == right)
            .unwrap_or(left.is_empty())
    })
    .unwrap_or_else(|| {
        c.with_view_bytes_rooted(right, <[u8]>::is_empty)
            .unwrap_or(true)
    })
}

/// `buf.equals(otherBuffer)`.
pub(crate) fn equals(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let other = arg(c, args, 0);
    ensure_built(is_uint8_array(c, other)?, || {
        not_a_buffer(c, other, "otherBuffer")
    })?;
    let same = view_bytes_equal(c, this, other);
    Ok(c.boolean(same))
}
