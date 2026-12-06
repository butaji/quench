//! Chunk values: what a Buffer, view or string is as a stream chunk, and the conversions a
//! push and `setEncoding` apply to them.

use super::*;

/// `chunk.length`.
pub(crate) fn length_of(c: &mut Context<'_>, chunk: RootId) -> Result<f64, RootedError> {
    number(c, chunk, "length")
}

pub(crate) fn is_buffer(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    let buffer = intrinsic(c, |i| i.class(Class::Buffer))?;
    c.instance_of_rooted(value, buffer)
}

pub(crate) fn is_view(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    c.has_builtin_brand_rooted(value, BuiltinBrand::ArrayBufferView)
}

/// `Stream._uint8ArrayToBuffer(chunk)`: a Buffer over the view's bytes.
pub(crate) fn view_to_buffer(c: &mut Context<'_>, view: RootId) -> Outcome {
    let buffer = get(c, view, "buffer")?;
    let offset = get(c, view, "byteOffset")?;
    let length = get(c, view, "byteLength")?;
    let class = intrinsic(c, |i| i.class(Class::Buffer))?;
    c.construct_rooted(class, class, &[buffer, offset, length])
}

/// A Buffer over `length` bytes of `chunk` from `start`.
pub(super) fn buffer_window(
    c: &mut Context<'_>,
    chunk: RootId,
    start: f64,
    length: f64,
) -> Outcome {
    let buffer = get(c, chunk, "buffer")?;
    let offset = number(c, chunk, "byteOffset")?;
    let offset = c.number(offset + start);
    let length = c.number(length);
    let class = intrinsic(c, |i| i.class(Class::Buffer))?;
    c.construct_rooted(class, class, &[buffer, offset, length])
}

/// `Buffer.from(string, encoding)`.
pub(crate) fn encode(c: &mut Context<'_>, string: RootId, encoding: RootId) -> Outcome {
    let bytes = crate::modules::buffer_shared_vm::encode_bytes(c, string, Some(encoding))?;
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

/// `Buffer.from(string, from).toString(to)`.
pub(super) fn reencode(c: &mut Context<'_>, string: RootId, from: RootId, to: RootId) -> Outcome {
    let bytes = crate::modules::buffer_shared_vm::encode_bytes(c, string, Some(from))?;
    let name = c.to_string(to)?;
    let canonical = crate::modules::buffer_codec::canonical_encoding(&name).unwrap_or("utf8");
    let units = crate::modules::buffer_codec::decode_units(&bytes, canonical);
    Ok(c.string_units_rooted(&units))
}

pub(super) fn default_encoding(c: &mut Context<'_>, encoding: RootId, state: RootId) -> Outcome {
    if c.truthy_rooted(encoding)? {
        Ok(encoding)
    } else {
        get(c, state, "defaultEncoding")
    }
}

pub(crate) fn set_encoding(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let encoding = arg(c, args, 0);
    let state = state_of(c, this)?;
    let decoder = state::string_decoder(c, encoding)?;
    put(c, state, "decoder", decoder)?;
    let decoder = get(c, state, "decoder")?;
    let name = get(c, decoder, "encoding")?;
    put(c, state, "encoding", name)?;
    let buffer = get(c, state, "buffer")?;
    let index = get(c, state, "bufferIndex")?;
    let pending = call_method(c, buffer, "slice", &[index])?;
    let mut content = Vec::new();
    for data in c.array_like_values_rooted(pending)? {
        let text = call_method(c, decoder, "write", &[data])?;
        content.extend(c.to_string_code_units(text)?);
    }
    put_number(c, buffer, "length", 0.0)?;
    put_number(c, state, "bufferIndex", 0.0)?;
    if !content.is_empty() {
        let text = c.string_units_rooted(&content);
        call_method(c, buffer, "push", &[text])?;
    }
    put_number(c, state, "length", content.len() as f64)?;
    Ok(this)
}

/// `Stream._isArrayBufferView(value)`.
pub(crate) fn is_view_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let view = is_view(c, value)?;
    Ok(c.boolean(view))
}

/// `Stream._isUint8Array(value)`.
pub(crate) fn is_uint8_array_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let bytes = c.has_builtin_brand_rooted(value, BuiltinBrand::Uint8Array)?;
    Ok(c.boolean(bytes))
}

/// `Stream._uint8ArrayToBuffer(chunk)`.
pub(crate) fn view_to_buffer_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    view_to_buffer(c, value)
}
