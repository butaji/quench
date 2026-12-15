//! Lookups over a `SourceMap` instance's sorted mapping entries: `findEntry`, and the origin
//! `findOrigin` reports.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The fields of a mapping entry, in Node's order.
const ENTRY_FIELDS: [&str; 6] = [
    "generatedLine",
    "generatedColumn",
    "originalSource",
    "originalLine",
    "originalColumn",
    "name",
];

/// The entry at or before generated `(line, column)`, by binary search over the sorted
/// mappings, or `None` before the first.
fn entry_at(
    c: &mut Context<'_>,
    this: RootId,
    line: f64,
    column: f64,
) -> Result<Option<RootId>, RootedError> {
    let mappings = slot(c, this, MAPPINGS_SLOT)?;
    let mappings = c.array_like_values_rooted(mappings)?;
    let position = |c: &mut Context<'_>, entry: RootId| -> Result<(f64, f64), RootedError> {
        let line = get(c, entry, "0")?;
        let column = get(c, entry, "1")?;
        Ok((c.to_number(line)?, c.to_number(column)?))
    };
    let before = |(entry_line, entry_column): (f64, f64)| {
        line < entry_line || (line == entry_line && column < entry_column)
    };
    let (mut first, mut count) = (0, mappings.len());
    while count > 1 {
        let step = count >> 1;
        let middle = first + step;
        if before(position(c, mappings[middle])?) {
            count = step;
        } else {
            first = middle;
            count -= step;
        }
    }
    let Some(&entry) = mappings.get(first) else {
        return Ok(None);
    };
    if first == 0 && before(position(c, entry)?) {
        return Ok(None);
    }
    Ok(Some(entry))
}

fn entry_field(c: &mut Context<'_>, entry: RootId, index: usize) -> Result<RootId, RootedError> {
    get(c, entry, &index.to_string())
}

/// `findEntry(lineOffset, columnOffset)`, zero-based.
pub(crate) fn find_entry(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let line = arg(c, args, 0);
    let line = c.to_number(line)?;
    let column = arg(c, args, 1);
    let column = c.to_number(column)?;
    let result = c.object_rooted()?;
    if let Some(entry) = entry_at(c, this, line, column)? {
        for (index, name) in ENTRY_FIELDS.iter().enumerate() {
            let value = entry_field(c, entry, index)?;
            let install_key = c.string_rooted(name);
            install_members(
                c,
                result,
                &[Member::Data(
                    Key::Rooted(install_key),
                    DataValue::Capture(0),
                )],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
    }
    Ok(result)
}

/// The origin an entry names for `findOrigin`: the original file's name and the generated
/// and original `[line, column]` pairs, as numbers.
pub(super) struct Origin {
    pub(super) name: RootId,
    pub(super) source: RootId,
    pub(super) generated: [f64; 2],
    pub(super) original: [f64; 2],
}

/// The entry's fields when its origin is defined: its name may be undefined, the rest may
/// not.
fn origin_fields(c: &mut Context<'_>, entry: RootId) -> Result<Option<[RootId; 6]>, RootedError> {
    let mut fields = Vec::with_capacity(ENTRY_FIELDS.len());
    for index in 0..ENTRY_FIELDS.len() {
        fields.push(entry_field(c, entry, index)?);
    }
    if fields[..ENTRY_FIELDS.len() - 1]
        .iter()
        .any(|value| is_undefined(c, *value))
    {
        return Ok(None);
    }
    Ok(<[RootId; 6]>::try_from(fields.as_slice()).ok())
}

/// The origin at or before generated `(line, column)`, or `None` when it has none.
pub(super) fn origin_at(
    c: &mut Context<'_>,
    this: RootId,
    line: f64,
    column: f64,
) -> Result<Option<Origin>, RootedError> {
    let Some(entry) = entry_at(c, this, line, column)? else {
        return Ok(None);
    };
    let Some([gen_line, gen_column, source, orig_line, orig_column, name]) =
        origin_fields(c, entry)?
    else {
        return Ok(None);
    };
    let [gen_line, gen_column, orig_line, orig_column] =
        [gen_line, gen_column, orig_line, orig_column].map(|value| number_of(c, value));
    Ok(Some(Origin {
        name,
        source,
        generated: [gen_line, gen_column],
        original: [orig_line, orig_column],
    }))
}

/// A field's value as a number, `NaN` when it is not one.
fn number_of(c: &mut Context<'_>, value: RootId) -> f64 {
    c.rooted_value(value)
        .and_then(|value| value.as_number())
        .unwrap_or(f64::NAN)
}
