//! `Buffer.prototype`'s numeric readers and writers (`readUInt16LE`, `writeDoubleBE`, the
//! BigInt forms and the variable-width `UIntLE`-style pair): their table and their operations.
use super::*;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// The width of an `Int32` accessor, the bound `checkInt` reports as a range.
const INT32_BYTES: usize = std::mem::size_of::<u32>();
/// The width of a `Float` accessor's single-precision form.
const FLOAT32_BYTES: usize = std::mem::size_of::<f32>();

/// One numeric accessor of `Buffer.prototype`.
#[derive(Clone, Copy)]
pub(super) enum Number {
    Unsigned,
    Signed,
    Float,
    BigUnsigned,
    BigSigned,
}

#[derive(Clone, Copy)]
pub(super) struct Accessor {
    pub(super) name: &'static str,
    pub(super) write: bool,
    kind: Number,
    /// Bytes per value; zero for `readUIntLE`-style accessors that take a byte count.
    pub(super) width: usize,
    little: bool,
}

const fn accessor(
    name: &'static str,
    write: bool,
    kind: Number,
    width: usize,
    little: bool,
) -> Accessor {
    Accessor {
        name,
        write,
        kind,
        width,
        little,
    }
}

/// `Buffer.prototype`'s numeric readers and writers.
pub(super) const ACCESSORS: &[Accessor] = &[
    accessor("readUInt8", false, Number::Unsigned, 1, true),
    accessor("readUInt16LE", false, Number::Unsigned, 2, true),
    accessor("readUInt16BE", false, Number::Unsigned, 2, false),
    accessor("readUInt32LE", false, Number::Unsigned, 4, true),
    accessor("readUInt32BE", false, Number::Unsigned, 4, false),
    accessor("readUIntLE", false, Number::Unsigned, 0, true),
    accessor("readUIntBE", false, Number::Unsigned, 0, false),
    accessor("readInt8", false, Number::Signed, 1, true),
    accessor("readInt16LE", false, Number::Signed, 2, true),
    accessor("readInt16BE", false, Number::Signed, 2, false),
    accessor("readInt32LE", false, Number::Signed, 4, true),
    accessor("readInt32BE", false, Number::Signed, 4, false),
    accessor("readIntLE", false, Number::Signed, 0, true),
    accessor("readIntBE", false, Number::Signed, 0, false),
    accessor("readFloatLE", false, Number::Float, 4, true),
    accessor("readFloatBE", false, Number::Float, 4, false),
    accessor("readDoubleLE", false, Number::Float, 8, true),
    accessor("readDoubleBE", false, Number::Float, 8, false),
    accessor("readBigUInt64LE", false, Number::BigUnsigned, 8, true),
    accessor("readBigUInt64BE", false, Number::BigUnsigned, 8, false),
    accessor("readBigInt64LE", false, Number::BigSigned, 8, true),
    accessor("readBigInt64BE", false, Number::BigSigned, 8, false),
    accessor("writeUInt8", true, Number::Unsigned, 1, true),
    accessor("writeUInt16LE", true, Number::Unsigned, 2, true),
    accessor("writeUInt16BE", true, Number::Unsigned, 2, false),
    accessor("writeUInt32LE", true, Number::Unsigned, 4, true),
    accessor("writeUInt32BE", true, Number::Unsigned, 4, false),
    accessor("writeUIntLE", true, Number::Unsigned, 0, true),
    accessor("writeUIntBE", true, Number::Unsigned, 0, false),
    accessor("writeInt8", true, Number::Signed, 1, true),
    accessor("writeInt16LE", true, Number::Signed, 2, true),
    accessor("writeInt16BE", true, Number::Signed, 2, false),
    accessor("writeInt32LE", true, Number::Signed, 4, true),
    accessor("writeInt32BE", true, Number::Signed, 4, false),
    accessor("writeIntLE", true, Number::Signed, 0, true),
    accessor("writeIntBE", true, Number::Signed, 0, false),
    accessor("writeFloatLE", true, Number::Float, 4, true),
    accessor("writeFloatBE", true, Number::Float, 4, false),
    accessor("writeDoubleLE", true, Number::Float, 8, true),
    accessor("writeDoubleBE", true, Number::Float, 8, false),
    accessor("writeBigUInt64LE", true, Number::BigUnsigned, 8, true),
    accessor("writeBigUInt64BE", true, Number::BigUnsigned, 8, false),
    accessor("writeBigInt64LE", true, Number::BigSigned, 8, true),
    accessor("writeBigInt64BE", true, Number::BigSigned, 8, false),
];

/// `boundsError(value, length[, type])`.
fn bounds_error(
    c: &mut Context<'_>,
    value: RootId,
    last: isize,
    name: Option<&str>,
) -> Result<RootedError, RootedError> {
    let number = validate_number(c, value, name.unwrap_or("offset"))?;
    let label = name.unwrap_or("offset");
    if number.floor() != number {
        return Ok(out_of_range(
            c,
            label,
            "an integer",
            value,
            Decoration::Shown,
        ));
    }
    if last < 0 {
        return out_of_bounds(c, None);
    }
    let minimum = if name.is_some() { 1 } else { 0 };
    Ok(out_of_range(
        c,
        label,
        &format!(">= {minimum} and <= {last}"),
        value,
        Decoration::Shown,
    ))
}

/// The accessor's offset, checked as Node checks it: a number naming `width` bytes inside the
/// buffer. Only the fixed-width accessors default it to 0.
fn checked_offset(
    c: &mut Context<'_>,
    offset: RootId,
    width: usize,
    length: usize,
    defaulted: bool,
) -> Result<usize, RootedError> {
    let number = if defaulted && is_undefined(c, offset) {
        0.0
    } else {
        validate_number(c, offset, "offset")?
    };
    if number.floor() != number || number < 0.0 || number + width as f64 > length as f64 {
        return Err(bounds_error(
            c,
            offset,
            length as isize - width as isize,
            None,
        )?);
    }
    Ok(number as usize)
}

/// The byte count a `readUIntLE`-style accessor takes.
fn checked_width(c: &mut Context<'_>, width: RootId) -> Result<usize, RootedError> {
    if is_undefined(c, width) {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            width,
            "byteLength",
            "number",
        )?);
    }
    let number = validate_number(c, width, "byteLength")?;
    if number.floor() != number || !(1.0..=MAX_VARIABLE_WIDTH as f64).contains(&number) {
        return Err(bounds_error(
            c,
            width,
            MAX_VARIABLE_WIDTH as isize,
            Some("byteLength"),
        )?);
    }
    Ok(number as usize)
}

/// The range text of `checkInt`'s `ERR_OUT_OF_RANGE`.
fn integer_range(width: usize, signed: bool, big: bool) -> String {
    let suffix = if big { "n" } else { "" };
    let bits = width * u8::BITS as usize;
    if width > INT32_BYTES {
        if signed {
            format!(
                ">= -(2{suffix} ** {}{suffix}) and < 2 ** {}{suffix}",
                bits - 1,
                bits - 1
            )
        } else {
            format!(">= 0{suffix} and < 2{suffix} ** {bits}{suffix}")
        }
    } else {
        let (minimum, maximum) = integer_limits(width, signed);
        format!(">= {minimum}{suffix} and <= {maximum}{suffix}")
    }
}

fn integer_limits(width: usize, signed: bool) -> (i128, i128) {
    let bits = (width * u8::BITS as usize) as u32;
    if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}

fn read_bytes(bytes: &[u8], little: bool) -> u128 {
    let mut value = 0u128;
    if little {
        for (index, byte) in bytes.iter().enumerate() {
            value |= u128::from(*byte) << (u8::BITS as usize * index);
        }
    } else {
        for byte in bytes {
            value = (value << u8::BITS) | u128::from(*byte);
        }
    }
    value
}

fn write_bytes(bytes: &mut [u8], value: u128, little: bool) {
    let count = bytes.len();
    for index in 0..count {
        let byte = (value >> (u8::BITS as usize * index)) as u8;
        if little {
            bytes[index] = byte
        } else {
            bytes[count - 1 - index] = byte
        }
    }
}

/// The byte width an accessor operates on: its own, or the byte count argument for the
/// variable-width pair.
pub(super) fn operand_width(
    c: &mut Context<'_>,
    spec: Accessor,
    given: RootId,
) -> Result<usize, RootedError> {
    if spec.width == 0 {
        checked_width(c, given)
    } else {
        Ok(spec.width)
    }
}

/// A numeric reader: the value of `width` bytes at `offset`.
pub(super) fn read_accessor(
    c: &mut Context<'_>,
    this: RootId,
    spec: Accessor,
    offset: RootId,
    width: usize,
    length: usize,
) -> Result<RootId, RootedError> {
    let offset = checked_offset(c, offset, width, length, spec.width != 0)?;
    let bytes = c.view_bytes_rooted(this).unwrap_or_default();
    let raw = read_bytes(&bytes[offset..offset + width], spec.little);
    let bits = (width * u8::BITS as usize) as u32;
    Ok(match spec.kind {
        Number::Unsigned => c.number(raw as f64),
        Number::Signed => {
            let shift = u128::BITS - bits;
            c.number((((raw as i128) << shift) >> shift) as f64)
        }
        Number::Float if width == FLOAT32_BYTES => c.number(f64::from(f32::from_bits(raw as u32))),
        Number::Float => c.number(f64::from_bits(raw as u64)),
        Number::BigUnsigned => c.bigint_rooted(raw as i128),
        Number::BigSigned => c.bigint_rooted(i128::from(raw as u64 as i64)),
    })
}

/// A numeric writer: stores `value` as `width` bytes at `offset`, returning the end offset.
pub(super) fn write_accessor(
    c: &mut Context<'_>,
    this: RootId,
    spec: Accessor,
    value: RootId,
    offset: RootId,
    width: usize,
    length: usize,
) -> Result<RootId, RootedError> {
    let raw = match spec.kind {
        Number::Float => {
            let number = c.to_number(value)?;
            let offset = checked_offset(c, offset, width, length, spec.width != 0)?;
            let raw = float_bits(number, width);
            return store(c, this, offset, width, raw, spec.little);
        }
        Number::Unsigned | Number::Signed => integer_bits(c, spec, value, offset, width)?,
        Number::BigUnsigned | Number::BigSigned => bigint_bits(c, spec, value, width)?,
    };
    let offset = checked_offset(c, offset, width, length, spec.width != 0)?;
    store(c, this, offset, width, raw, spec.little)
}

/// The bit pattern a float accessor stores.
fn float_bits(number: f64, width: usize) -> u128 {
    if width == FLOAT32_BYTES {
        u128::from((number as f32).to_bits())
    } else {
        u128::from(number.to_bits())
    }
}

/// The bit pattern of an integer accessor's `value`, after Node's range check.
fn integer_bits(
    c: &mut Context<'_>,
    spec: Accessor,
    value: RootId,
    offset: RootId,
    width: usize,
) -> Result<u128, RootedError> {
    let number = c.to_number(value)?;
    if spec.width == 1 && !is_undefined(c, offset) {
        validate_number(c, offset, "offset")?;
    }
    let signed = matches!(spec.kind, Number::Signed);
    let (minimum, maximum) = integer_limits(width, signed);
    if number > maximum as f64 || number < minimum as f64 {
        let range = integer_range(width, signed, false);
        return Err(out_of_range(c, "value", &range, value, Decoration::Shown));
    }
    let integer = if number.is_finite() {
        number.trunc() as i128
    } else {
        0
    };
    Ok(integer as u128)
}

/// The bit pattern of a BigInt accessor's `value`, after Node's range check.
fn bigint_bits(
    c: &mut Context<'_>,
    spec: Accessor,
    value: RootId,
    width: usize,
) -> Result<u128, RootedError> {
    if c.value_type_rooted(value) != Some(quench_runtime::ValueType::BigInt) {
        let error =
            c.type_error_rooted("Cannot mix BigInt and other types, use explicit conversions")?;
        return Err(c.throw(error));
    }
    let integer: i128 = c.to_string(value)?.parse().unwrap_or_default();
    let signed = matches!(spec.kind, Number::BigSigned);
    let (minimum, maximum) = integer_limits(width, signed);
    if integer > maximum || integer < minimum {
        let range = integer_range(width, signed, true);
        return Err(out_of_range(c, "value", &range, value, Decoration::Shown));
    }
    Ok(integer as u128)
}

fn store(
    c: &mut Context<'_>,
    view: RootId,
    offset: usize,
    width: usize,
    raw: u128,
    little: bool,
) -> Result<RootId, RootedError> {
    c.with_buffer_bytes_mut_rooted(view, |bytes| {
        write_bytes(&mut bytes[offset..offset + width], raw, little)
    });
    Ok(c.number((offset + width) as f64))
}
