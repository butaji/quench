//! The positions and byte moves every read and write shares.

use super::*;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// A validated read or write position: the descriptor's own offset, or an absolute one.
pub(super) fn position(
    c: &mut Context<'_>,
    value: RootId,
    length: f64,
) -> Result<Option<u64>, RootedError> {
    if is_nullish(c, value) {
        return Ok(None);
    }
    if c.rooted_value(value)
        .is_some_and(|value| value.as_number().is_some())
    {
        let position = args::integer(
            c,
            value,
            "position",
            CURRENT_POSITION,
            args::MAX_SAFE_INTEGER,
        )?;
        return Ok((position >= 0.0).then_some(position as u64));
    }
    if matches!(
        c.value_type_rooted(value),
        Some(quench_runtime::ValueType::BigInt)
    ) {
        return bigint_position(c, value, length);
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            value,
            "position",
            "of type bigint or integer",
        )?,
    )
}

/// A bigint position, which must lie from `-1` (the descriptor's offset) to the largest offset
/// that keeps the transfer's end within `i64`.
fn bigint_position(
    c: &mut Context<'_>,
    value: RootId,
    length: f64,
) -> Result<Option<u64>, RootedError> {
    let position = c.to_string(value)?.parse::<i128>().unwrap_or(i128::MAX);
    let maximum = i128::from(i64::MAX) - length as i128;
    if !(-1..=maximum).contains(&position) {
        let requirement = format!(">= -1 && <= {maximum}");
        return Err(out_of_range(
            c,
            "position",
            &requirement,
            value,
            Decoration::Shown,
        ));
    }
    Ok((position >= 0).then_some(position as u64))
}

/// Read `length` bytes at `position` into `view[offset..]`: the bytes read.
pub(crate) fn read_into(
    c: &mut Context<'_>,
    fd: i32,
    view: RootId,
    offset: usize,
    length: usize,
    position: Option<u64>,
) -> io::Result<usize> {
    let fs = crate::modules::js::node_state(c).borrow().fs.clone();
    let read = c.with_buffer_bytes_mut_rooted(view, |bytes| {
        let window = &mut bytes[offset..offset + length];
        fs.with_descriptor(fd, |file| match position {
            Some(position) => file.read_at(window, position),
            None => file.read(window),
        })
    });
    read.unwrap_or(Ok(0))
}

/// Write all of `bytes` at `position` (or the descriptor's offset): the bytes written.
pub(crate) fn write_bytes(
    c: &mut Context<'_>,
    fd: i32,
    bytes: &[u8],
    position: Option<u64>,
) -> io::Result<usize> {
    let fs = crate::modules::js::node_state(c).borrow().fs.clone();
    fs.write_descriptor(fd, bytes, position)
}

pub(super) fn number_or(c: &mut Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

/// The bytes a string argument encodes to under `encoding`.
pub(super) fn encode_string(
    c: &mut Context<'_>,
    text: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    let encoding = args::encoding_value(c, encoding, UTF8)?;
    let name = match encoding {
        Encoding::Text(name) => name,
        Encoding::Buffer => "utf8",
    };
    let units = c.string_code_units(text)?.unwrap_or_default();
    Ok(crate::modules::buffer_codec::encode_units(&units, name))
}
