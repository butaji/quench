//! `new SourceMap(payload)`: decoding a payload's sections into the sorted mapping entries
//! the instance keeps, and the instance's payload and line-length accessors.

use super::decode::{Mapping, parse_map};
use super::*;

/// `new SourceMap(payload[, { lineLengths }])`.
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if c.new_target_rooted().is_none() {
        let error =
            c.type_error_rooted("Class constructor SourceMap cannot be invoked without 'new'")?;
        return Err(c.throw(error));
    }
    let payload = arg(c, args, 0);
    let options = arg(c, args, 1);
    let line_lengths = if is_undefined(c, options) {
        c.undefined()
    } else {
        get(c, options, "lineLengths")?
    };
    let payload = clone_payload(c, payload)?;
    let mappings = decode_payload(c, payload)?;
    let entries = mapping_entries(c, mappings)?;
    crate::modules::private_slots::write(c, this, MAPPINGS_SLOT, entries)?;
    crate::modules::private_slots::write(c, this, PAYLOAD_SLOT, payload)?;
    if c.is_array_rooted(line_lengths)? && !c.array_like_values_rooted(line_lengths)?.is_empty() {
        crate::modules::private_slots::write(c, this, LINE_LENGTHS_SLOT, line_lengths)?;
    }
    Ok(c.undefined())
}

/// The mappings of a payload's `sections` (each at its offset), or of the payload itself,
/// sorted by generated position.
fn decode_payload(c: &mut Context<'_>, payload: RootId) -> Result<Vec<Mapping>, RootedError> {
    let mut mappings = Vec::new();
    let sections = get(c, payload, "sections")?;
    if c.truthy_rooted(sections)? {
        for section in c.array_like_values_rooted(sections)? {
            let offset = get(c, section, "offset")?;
            let line = get(c, offset, "line")?;
            let line = c.to_number(line)?;
            let column = get(c, offset, "column")?;
            let column = c.to_number(column)?;
            let map = get(c, section, "map")?;
            parse_map(c, map, line, column, &mut mappings)?;
        }
    } else {
        parse_map(c, payload, 0.0, 0.0, &mut mappings)?;
    }
    mappings.sort_by(|left, right| {
        left.line
            .total_cmp(&right.line)
            .then(left.column.total_cmp(&right.column))
    });
    Ok(mappings)
}

/// The `[line, column, source, originalLine, originalColumn, name]` entry arrays of
/// `mappings`, in order.
fn mapping_entries(c: &mut Context<'_>, mappings: Vec<Mapping>) -> Result<RootId, RootedError> {
    let mut entries = Vec::with_capacity(mappings.len());
    for mapping in mappings {
        let line = c.number(mapping.line);
        let column = c.number(mapping.column);
        let entry = match mapping.origin {
            Some([source, original_line, original_column, name]) => {
                c.array_rooted(&[line, column, source, original_line, original_column, name])?
            }
            None => c.array_rooted(&[line, column])?,
        };
        entries.push(entry);
    }
    c.array_rooted(&entries)
}

pub(crate) fn payload(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let payload = slot(c, this, PAYLOAD_SLOT)?;
    clone_payload(c, payload)
}

pub(crate) fn line_lengths_getter(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let lengths = slot(c, this, LINE_LENGTHS_SLOT)?;
    if is_undefined(c, lengths) {
        return Ok(lengths);
    }
    let values = c.array_like_values_rooted(lengths)?;
    c.array_rooted(&values)
}
