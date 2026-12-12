//! `node:buffer` in Rust: the `Buffer` class (Node's `FastBuffer`, a `Uint8Array` subclass),
//! its statics, its prototype and the module's exports. Byte work goes through the buffer
//! binding (`buffer_binding_shared_vm`) and codecs (`buffer_codec`).

use crate::modules::buffer_binding_shared_vm as binding;
use crate::modules::buffer_codec as codec;
use crate::modules::js::{Context, FOURTH_ARGUMENT, THIRD_ARGUMENT, arg, get, is_undefined};
use crate::modules::node_errors_shared_vm::throw_with_code;
use crate::modules::util_shared_vm::validate_number;
use quench_runtime::{BuiltinBrand, RootId, RootedError};

#[path = "buffer_module/accessors.rs"]
mod accessors;
#[path = "buffer_module/bytes.rs"]
mod bytes;
#[path = "buffer_module/class.rs"]
mod class;
#[path = "buffer_module/construct.rs"]
mod construct;
#[path = "buffer_module/query.rs"]
mod query;
#[path = "buffer_module/transfer.rs"]
mod transfer;

pub(crate) use bytes::{index_of, slice, swap};
pub(crate) use class::{alias_get, build_class, exports, inspect, slow_buffer};
pub(crate) use construct::{alloc_unsafe, fast_constructor, of};
pub(crate) use query::{byte_length, concat, equals, is_buffer, is_encoding, static_compare};
pub(crate) use transfer::{encoding_slice, to_json};

use bytes::{compare_ranges, copy_into, copy_view_bytes, search_operands};
use construct::{alloc_filled, from, show_flagged_deprecation};
use transfer::{decode_range, encoding_data, encoding_write_units, fill_buffer, write_string};

/// `buffer.kMaxLength`: the largest typed array the engine makes.
pub(crate) const MAX_LENGTH: f64 = quench_runtime::units::MAX_SAFE_INTEGER;
/// `buffer.INSPECT_MAX_BYTES`.
const INSPECT_MAX_BYTES: usize = 50;
/// `Buffer.poolSize`.
const POOL_SIZE: f64 = 65_536.0;
/// The widest `readUIntLE`/`writeUIntLE` byte count.
const MAX_VARIABLE_WIDTH: usize = 6;
/// `bidirectionalIndexOf` clamps a numeric byte offset to the int32 range.
const INDEX_OFFSET_MAX: f64 = 2_147_483_647.0;
const INDEX_OFFSET_MIN: f64 = -2_147_483_648.0;
/// `Buffer()`'s deprecation warning and code.
const DEPRECATION: (&str, &str) = (
    "Buffer() is deprecated due to security and usability issues. Please use the Buffer.alloc(), Buffer.allocUnsafe(), or Buffer.from() methods instead.",
    "DEP0005",
);
/// The frames `showFlaggedDeprecation` searches for a node_modules caller.
const DEPRECATION_FRAMES: f64 = 3.0;
/// Bytes per character `toString` and `write` default to.
const DEFAULT_ENCODING: &str = "utf8";
const SEARCH_FIRST: u8 = 0;
const SEARCH_LAST: u8 = 1;
const SEARCH_INCLUDES: u8 = 2;
/// `compare`'s range arguments after `target`, in call order: each operand's start, then its end.
/// `compare`'s operands (target, source), each with a range of two ends (start, end).
const COMPARE_OPERANDS: usize = 2;
const RANGE_ENDS: usize = 2;
const COMPARE_RANGE_NAMES: [[&str; RANGE_ENDS]; COMPARE_OPERANDS] =
    [["targetStart", "targetEnd"], ["sourceStart", "sourceEnd"]];

fn number_of(c: &Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

fn is_uint8_array(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    c.has_builtin_brand_rooted(value, BuiltinBrand::Uint8Array)
}

fn length_of(c: &Context<'_>, view: RootId) -> usize {
    c.with_buffer_bytes_rooted(view, <[u8]>::len)
        .unwrap_or_default()
}

/// `ERR_OUT_OF_RANGE`: `The value of "<name>" is out of range. It must be <range>. Received ...`.
fn out_of_range(
    c: &mut Context<'_>,
    name: &str,
    range: &str,
    value: RootId,
) -> Result<RootedError, RootedError> {
    let received = super::util_shared_vm::range_error_received(c, value)?;
    let error = c.range_error_rooted(&format!(
        "The value of \"{name}\" is out of range. It must be {range}. Received {received}"
    ))?;
    Ok(throw_with_code(
        c,
        error,
        crate::modules::codes::OUT_OF_RANGE,
    ))
}

/// `ERR_BUFFER_OUT_OF_BOUNDS`.
fn out_of_bounds(c: &mut Context<'_>, name: Option<&str>) -> Result<RootedError, RootedError> {
    let message = match name {
        Some(name) => format!("\"{name}\" is outside of buffer bounds"),
        None => "Attempt to access memory outside buffer bounds".to_owned(),
    };
    let error = c.range_error_rooted(&message)?;
    Ok(throw_with_code(
        c,
        error,
        crate::modules::codes::BUFFER_OUT_OF_BOUNDS,
    ))
}

fn unknown_encoding(c: &mut Context<'_>, encoding: RootId) -> Result<RootedError, RootedError> {
    let name = c.to_string(encoding)?;
    let error = c.type_error_rooted(&format!("Unknown encoding: {name}"))?;
    Ok(throw_with_code(
        c,
        error,
        crate::modules::codes::UNKNOWN_ENCODING,
    ))
}

fn not_a_buffer(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<RootedError, RootedError> {
    super::util_shared_vm::argument_type_error_with_expected(
        c,
        value,
        name,
        "an instance of Buffer or Uint8Array",
    )
}

/// `validateOffset(value, name, 0, maximum)`.
fn validate_offset(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    maximum: f64,
) -> Result<usize, RootedError> {
    let maximum = c.number(maximum);
    Ok(super::util_shared_vm::validate_integer(c, value, name, 0.0, maximum)? as usize)
}

/// `normalizeEncoding`: a canonical encoding name, `utf8` for undefined or empty.
fn encoding_of(c: &mut Context<'_>, encoding: RootId) -> Result<Option<&'static str>, RootedError> {
    if is_undefined(c, encoding) {
        return Ok(Some(DEFAULT_ENCODING));
    }
    match c.string_text(encoding)? {
        Some(name) if name.is_empty() => Ok(Some(DEFAULT_ENCODING)),
        Some(name) => Ok(codec::canonical_encoding(&name)),
        None => Ok(None),
    }
}

/// The encoding `encoding` names, or `ERR_UNKNOWN_ENCODING`.
fn required_encoding(c: &mut Context<'_>, encoding: RootId) -> Result<&'static str, RootedError> {
    match encoding_of(c, encoding)? {
        Some(name) => Ok(name),
        None => Err(unknown_encoding(c, encoding)?),
    }
}

/// `toInteger(n, default)`.
fn to_integer(c: &mut Context<'_>, value: RootId, default: f64) -> Result<f64, RootedError> {
    let number = c.to_number(value)?;
    if !number.is_nan() && (-MAX_LENGTH..=MAX_LENGTH).contains(&number) {
        Ok(number.floor())
    } else {
        Ok(default)
    }
}

/// `adjustOffset(offset, length)`.
fn adjust_offset(c: &mut Context<'_>, offset: RootId, length: usize) -> Result<usize, RootedError> {
    Ok(quench_runtime::units::relative_index(
        c.to_number(offset)?,
        length,
    ))
}

/// The canonical `Buffer` constructor and its prototype.
pub(crate) struct Classes {
    pub(crate) buffer: RootId,
    pub(crate) prototype: RootId,
}

fn classes(c: &mut Context<'_>) -> Result<Classes, RootedError> {
    let buffer = super::buffer_shared_vm::fast_buffer(c)?;
    let prototype = get(c, buffer, "prototype")?;
    Ok(Classes { buffer, prototype })
}

/// A Buffer view of `args` as `new Uint8Array(...args)` makes it, with `Buffer.prototype`.
fn construct_view(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let Classes { buffer, .. } = classes(c)?;
    let global = c.global_root()?;
    let uint8 = get(c, global, "Uint8Array")?;
    c.construct_rooted(uint8, buffer, args)
}

/// A zero-filled Buffer of `size` bytes.
fn zeroed(c: &mut Context<'_>, size: usize) -> Result<RootId, RootedError> {
    super::buffer_shared_vm::from_vec(c, vec![0; size])
}

fn from_bytes(c: &mut Context<'_>, bytes: Vec<u8>) -> Result<RootId, RootedError> {
    super::buffer_shared_vm::from_vec(c, bytes)
}

/// `validateNumber(size, 'size', 0, kMaxLength)`.
fn validate_size(c: &mut Context<'_>, size: RootId) -> Result<usize, RootedError> {
    let number = validate_number(c, size, "size")?;
    if !(0.0..=MAX_LENGTH).contains(&number) {
        return Err(out_of_range(
            c,
            "size",
            &format!(">= 0 && <= {MAX_LENGTH}"),
            size,
        )?);
    }
    Ok(number as usize)
}

/// `ParseArrayIndex` of `args[position]` for `compareOffset`-style bounds.
fn compare_bound(
    c: &mut Context<'_>,
    args: &[RootId],
    position: usize,
    name: &str,
    default: usize,
    maximum: usize,
) -> Result<usize, RootedError> {
    let value = arg(c, args, position);
    if is_undefined(c, value) {
        Ok(default)
    } else {
        validate_offset(c, value, name, maximum as f64)
    }
}

/// `Buffer`: `new Buffer(...)` and `Buffer(...)` both make a Buffer; a typed-array style
/// argument list (a length, or an ArrayBuffer with offset and length) makes it as
/// `Uint8Array` does, anything else as `Buffer.from` does.
pub(crate) fn constructor(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    show_flagged_deprecation(c)?;
    let first = arg(c, args, 0);
    if number_of(c, first).is_some() {
        let second = arg(c, args, 1);
        if c.string_text(second)?.is_some() {
            return Err(super::util_shared_vm::argument_type_error(
                c, first, "string", "string",
            )?);
        }
        return alloc(c, first, &[first]);
    }
    if c.has_builtin_brand_rooted(first, BuiltinBrand::AnyArrayBuffer)?
        && c.new_target_rooted().is_some()
    {
        return construct_view(c, args);
    }
    let (second, third) = (arg(c, args, 1), arg(c, args, THIRD_ARGUMENT));
    from(c, first, second, third)
}

/// `Buffer.from(value[, encodingOrOffset[, length]])`.
pub(crate) fn static_from(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (value, second, third) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    from(c, value, second, third)
}

/// `Buffer.alloc(size[, fill[, encoding]])`.
pub(crate) fn alloc(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let size = arg(c, args, 0);
    let size = validate_size(c, size)?;
    let fill_value = arg(c, args, 1);
    let encoding = arg(c, args, THIRD_ARGUMENT);
    alloc_filled(c, size, fill_value, encoding)
}

/// `Buffer.copyBytesFrom(view[, offset[, length]])`: a copy of a typed array's elements'
/// bytes.
pub(crate) fn copy_bytes_from(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let offset = arg(c, args, 1);
    let length = arg(c, args, THIRD_ARGUMENT);
    copy_view_bytes(c, view, offset, length)
}

/// `buf.toString([encoding[, start[, end]]])`.
pub(crate) fn to_string(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let bytes = c.view_bytes_rooted(this).unwrap_or_default();
    if args.is_empty() {
        return binding::decode_bytes(c, &bytes, DEFAULT_ENCODING);
    }
    let start = arg(c, args, 1);
    let end = arg(c, args, THIRD_ARGUMENT);
    let encoding = arg(c, args, 0);
    decode_range(c, &bytes, start, end, encoding)
}

/// `compare`'s ranges, `[start, end]` for the target and then the source: a start defaults to 0
/// under `MAX_LENGTH`, an end to its operand's length, which also caps it.
fn compare_range_bounds(
    c: &mut Context<'_>,
    args: &[RootId],
    lengths: [usize; COMPARE_OPERANDS],
) -> Result<[[usize; RANGE_ENDS]; COMPARE_OPERANDS], RootedError> {
    let mut bounds = [[0; RANGE_ENDS]; COMPARE_OPERANDS];
    let mut position = 1;
    for ((range, [start, end]), length) in bounds.iter_mut().zip(COMPARE_RANGE_NAMES).zip(lengths) {
        *range = [
            compare_bound(c, args, position, start, 0, MAX_LENGTH as usize)?,
            compare_bound(c, args, position + 1, end, length, length)?,
        ];
        position += range.len();
    }
    Ok(bounds)
}

/// `buf.compare(target[, targetStart[, targetEnd[, sourceStart[, sourceEnd]]]])`.
pub(crate) fn compare(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = arg(c, args, 0);
    if !is_uint8_array(c, target)? {
        return Err(not_a_buffer(c, target, "target")?);
    }
    let missing = c.undefined();
    if args.len() <= 1 {
        return binding::compare(c, missing, &[this, target]);
    }
    let target_length = length_of(c, target);
    let source_length = length_of(c, this);
    let [[target_start, target_end], [source_start, source_end]] =
        compare_range_bounds(c, args, [target_length, source_length])?;
    compare_ranges(
        c,
        this,
        target,
        [target_start, source_start, target_end, source_end],
    )
}

/// `buf.copy(target[, targetStart[, sourceStart[, sourceEnd]]])`.
pub(crate) fn copy(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = arg(c, args, 0);
    let target_start = arg(c, args, 1);
    let source_start = arg(c, args, THIRD_ARGUMENT);
    let source_end = arg(c, args, FOURTH_ARGUMENT);
    copy_into(c, this, target, [target_start, source_start, source_end])
}

/// `buf.fill(value[, offset[, end]][, encoding])`.
pub(crate) fn fill(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (value, offset, end, encoding) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    fill_buffer(c, this, value, offset, end, encoding, true)
}

/// `buf.write(string[, offset[, length]][, encoding])`.
pub(crate) fn write(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let string = arg(c, args, 0);
    let (offset, count, encoding) = (
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    write_string(c, this, string, offset, count, encoding)
}

/// `buf.<encoding>Write(string[, offset[, length]])`, as `internal/buffer.js` defines them.
pub(crate) fn encoding_write(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let encoding = encoding_data(c)?;
    let string = arg(c, args, 0);
    let offset = arg(c, args, 1);
    let count = arg(c, args, THIRD_ARGUMENT);
    encoding_write_units(c, this, encoding, string, offset, count)
}

/// `indexOfBuffer`-style search of `buffer` for `value`, starting at the offset and encoding
/// arguments, in the given direction.
fn search(
    c: &mut Context<'_>,
    buffer: RootId,
    args: &[RootId],
    forward: bool,
) -> Result<f64, RootedError> {
    let value = arg(c, args, 0);
    let offset = arg(c, args, 1);
    let encoding = arg(c, args, THIRD_ARGUMENT);
    search_operands(c, buffer, value, offset, encoding, forward)
}

/// Every numeric reader and writer of `Buffer.prototype`; the data is its `ACCESSORS` index.
pub(crate) fn numeric(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let spec = accessors::ACCESSORS[number_of(c, data).unwrap_or_default() as usize];
    let length = length_of(c, this);
    let (value, offset, width_arg) = if spec.write {
        (
            Some(arg(c, args, 0)),
            arg(c, args, 1),
            arg(c, args, THIRD_ARGUMENT),
        )
    } else {
        (None, arg(c, args, 0), arg(c, args, 1))
    };
    let width = accessors::operand_width(c, spec, width_arg)?;
    match value {
        Some(value) => accessors::write_accessor(c, this, spec, value, offset, width, length),
        None => accessors::read_accessor(c, this, spec, offset, width, length),
    }
}
