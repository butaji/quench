//! Argument validation and conversion: Node's `validate*` checks and the byte and string
//! forms a binary input or output takes.

use super::*;

// ---- Argument conversion -------------------------------------------------------------

/// Node's formatted lists of the types an argument accepts.
pub(crate) mod accepts {
    pub(crate) const DATA: &str =
        "of type string or an instance of Buffer, TypedArray, or DataView";
    pub(crate) const BINARY_LIKE: &str =
        "of type string or an instance of ArrayBuffer, Buffer, TypedArray, or DataView";
    pub(crate) const BUFFER_SOURCE: &str =
        "an instance of ArrayBuffer, Buffer, TypedArray, or DataView";
    pub(crate) const KEY_LIKE: &str = "of type string or an instance of ArrayBuffer, Buffer, TypedArray, DataView, KeyObject, or CryptoKey";
    pub(crate) const VIEW: &str = "an instance of Buffer, TypedArray, or DataView";
}

pub(crate) fn is_view(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    c.has_builtin_brand_rooted(value, BuiltinBrand::ArrayBufferView)
}

pub(crate) fn is_any_buffer(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    c.has_builtin_brand_rooted(value, BuiltinBrand::AnyArrayBuffer)
}

/// The bytes of an ArrayBuffer, SharedArrayBuffer or view.
pub(crate) fn buffer_bytes(c: &Context<'_>, value: RootId) -> Option<Vec<u8>> {
    c.with_buffer_bytes_rooted(value, <[u8]>::to_vec)
}

/// A string's bytes as `Buffer.from(string, encoding)` makes them; `'buffer'` means UTF-8.
pub(crate) fn string_bytes(
    c: &mut Context<'_>,
    value: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    let encoding = match c.string_text(encoding)? {
        Some(name) if name == "buffer" => None,
        _ => Some(encoding),
    };
    crate::modules::buffer_shared_vm::encode_bytes(c, value, encoding)
}

/// Node's `getArrayBufferOrView`: a string (under `encoding`), an ArrayBuffer or a view.
pub(crate) fn binary_like(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    if is_string(c, value) {
        return string_bytes(c, value, encoding);
    }
    match buffer_bytes(c, value) {
        Some(bytes) => Ok(bytes),
        None => Err(errors::invalid_type(c, value, name, accepts::BINARY_LIKE)),
    }
}

/// A hex string spells one byte per pair of digits.
const HEX_PAIR: usize = 2;

/// Node's `validateEncoding`: hex input must have an even length.
pub(crate) fn validate_encoding(
    c: &mut Context<'_>,
    data: RootId,
    encoding: RootId,
) -> Result<(), RootedError> {
    let Some(name) = c.string_text(encoding)? else {
        return Ok(());
    };
    let length = c.string_code_units(data)?.map_or(0, |units| units.len());
    if canonical_encoding(&name) == Some("hex") && length % HEX_PAIR != 0 {
        let message = format!("is invalid for data of length {length}");
        return Err(errors::invalid_value(c, encoding, "encoding", &message));
    }
    Ok(())
}

pub(crate) fn canonical_encoding(name: &str) -> Option<&'static str> {
    crate::modules::buffer_codec::canonical_encoding(name)
}

/// The `update(data, encoding)` input shared by Hash, Hmac, Sign and Verify: a string under
/// `encoding`, or a view's bytes.
pub(crate) fn update_data(
    c: &mut Context<'_>,
    data: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    if is_string(c, data) {
        validate_encoding(c, data, encoding)?;
        let units = c.string_code_units(data)?.unwrap_or_default();
        let canonical = match c.string_text(encoding)? {
            Some(name) => canonical_encoding(&name).unwrap_or("utf8"),
            None => "utf8",
        };
        return Ok(crate::modules::buffer_codec::encode_units(
            &units, canonical,
        ));
    }
    ensure(!is_view(c, data)?, || {
        errors::invalid_type(c, data, "data", accepts::DATA)
    })?;
    Ok(buffer_bytes(c, data).unwrap_or_default())
}

/// Bytes as the native layer returns them: a Buffer, or a string under a known encoding.
pub(crate) fn encode_output(c: &mut Context<'_>, bytes: Vec<u8>, encoding: RootId) -> Outcome {
    let canonical = match c.string_text(encoding)? {
        Some(name) => canonical_encoding(&name),
        None => None,
    };
    match canonical {
        Some(canonical) => {
            let units = crate::modules::buffer_codec::decode_units(&bytes, canonical);
            Ok(c.string_units_rooted(&units))
        }
        None => buffer(c, bytes),
    }
}

/// `validateString`.
pub(crate) fn string_argument(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<String, RootedError> {
    match c.string_text(value)? {
        Some(text) => Ok(text),
        None => Err(errors::invalid_type(c, value, name, "of type string")),
    }
}

/// `validateFunction`.
pub(crate) fn callback_argument(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    if c.is_callable_rooted(value)? {
        Ok(value)
    } else {
        Err(errors::invalid_type(c, value, name, "of type function"))
    }
}

/// `validateObject` (null and arrays rejected, functions accepted only where Node does).
pub(crate) fn object_argument(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    if c.is_object_rooted(value)? && !c.is_array_rooted(value)? {
        Ok(value)
    } else {
        Err(errors::invalid_type(c, value, name, "of type object"))
    }
}

use crate::modules::node_errors_shared_vm::ensure;
/// `validateInt32`/`validateUint32`/`validateInteger` with Node's bounds.
pub(crate) use crate::modules::util_shared_vm::validate_integer_in as integer_argument;

/// A member of an options object; `undefined` when the options are nullish.
pub(crate) fn option(c: &mut Context<'_>, options: RootId, name: &str) -> Outcome {
    if is_nullish(c, options) || !c.is_object_rooted(options)? {
        return Ok(c.undefined());
    }
    get(c, options, name)
}
