//! The head's header fields: the raw lines folded once into the cached object, and each field's
//! repeats combined by the rule its name gives (`matchKnownFields`).

use super::*;
use crate::modules::http_protocol::NON_REPEATABLE_HEADERS;

/// The raw lines a header takes: its field name and its value.
const FIELD_LINE_WIDTH: usize = 2;

#[derive(Clone, Copy)]
pub(super) enum Fold {
    Headers,
    HeadersDistinct,
    Trailers,
    TrailersDistinct,
}

impl Fold {
    fn slot(self) -> Slot {
        match self {
            Self::Headers => Slot::Headers,
            Self::HeadersDistinct => Slot::HeadersDistinct,
            Self::Trailers => Slot::Trailers,
            Self::TrailersDistinct => Slot::TrailersDistinct,
        }
    }

    fn source(self) -> (&'static str, Slot) {
        match self {
            Self::Headers | Self::HeadersDistinct => ("rawHeaders", Slot::HeadersCount),
            Self::Trailers | Self::TrailersDistinct => ("rawTrailers", Slot::TrailersCount),
        }
    }

    fn distinct(self) -> bool {
        matches!(self, Self::HeadersDistinct | Self::TrailersDistinct)
    }
}

pub(super) fn set_folded(
    c: &mut Context<'_>,
    this: RootId,
    fold: Fold,
    args: &[RootId],
) -> Outcome {
    let value = arg(c, args, 0);
    put_slot(c, this, fold.slot(), value)?;
    Ok(c.undefined())
}

/// The `headers`-family getter: the raw lines folded once into the cached object.
pub(super) fn folded(c: &mut Context<'_>, this: RootId, fold: Fold) -> Outcome {
    let cached = get_slot(c, this, fold.slot())?;
    if c.truthy_rooted(cached)? {
        return Ok(cached);
    }
    let destination = c.object_rooted()?;
    put_slot(c, this, fold.slot(), destination)?;
    let (source, count) = fold.source();
    let raw = get(c, this, source)?;
    let count = get_slot(c, this, count)?;
    let count = c.to_number(count)? as usize;
    let lines = c.array_like_values_rooted(raw)?;
    for pair in lines
        .chunks(FIELD_LINE_WIDTH)
        .take(count.div_ceil(FIELD_LINE_WIDTH))
    {
        let field = pair[0];
        let value = pair.get(1).copied().unwrap_or_else(|| c.undefined());
        if fold.distinct() {
            add_header_line_distinct(c, field, value, destination)?;
        } else {
            add_header_line(c, this, field, value, destination)?;
        }
    }
    Ok(destination)
}

pub(crate) fn add_header_lines(
    c: &mut Context<'_>,
    this: RootId,
    headers: RootId,
    count: RootId,
) -> Result<(), RootedError> {
    if is_nullish(c, headers) || number(c, headers, "length")? == 0.0 {
        return Ok(());
    }
    let (raw, count_slot, destination) = if truthy_member(c, this, "complete")? {
        ("rawTrailers", Slot::TrailersCount, Slot::Trailers)
    } else {
        ("rawHeaders", Slot::HeadersCount, Slot::Headers)
    };
    put(c, this, raw, headers)?;
    put_slot(c, this, count_slot, count)?;
    let destination = get_slot(c, this, destination)?;
    if c.truthy_rooted(destination)? {
        let count = c.to_number(count)? as usize;
        let lines = c.array_like_values_rooted(headers)?;
        for pair in lines
            .chunks(FIELD_LINE_WIDTH)
            .take(count.div_ceil(FIELD_LINE_WIDTH))
        {
            let value = pair.get(1).copied().unwrap_or_else(|| c.undefined());
            add_header_line(c, this, pair[0], value, destination)?;
        }
    }
    Ok(())
}

/// How repeats of a field combine (`matchKnownFields`).
enum Repeat {
    /// Only the first is kept (or joined, with `joinDuplicateHeaders`).
    First,
    /// `set-cookie`: an array of every value.
    Array,
    /// Joined with the separator.
    Join(&'static str),
}

fn repeat_of(field: &str) -> Repeat {
    use crate::modules::keys::COOKIE;
    use crate::modules::keys::SET_COOKIE;
    if field == SET_COOKIE {
        Repeat::Array
    } else if field == COOKIE {
        Repeat::Join("; ")
    } else if field == "content-length" || NON_REPEATABLE_HEADERS.contains(&field) {
        Repeat::First
    } else {
        Repeat::Join(", ")
    }
}

/// `_addHeaderLine(field, value, dest)`.
pub(super) fn add_header_line(
    c: &mut Context<'_>,
    this: RootId,
    field: RootId,
    value: RootId,
    destination: RootId,
) -> Result<(), RootedError> {
    let field = c.to_string(field)?.to_lowercase();
    let current = get(c, destination, &field)?;
    match repeat_of(&field) {
        Repeat::Array => {
            if is_undefined(c, current) {
                let values = c.array_rooted(&[value])?;
                put(c, destination, &field, values)
            } else {
                call_method(c, current, "push", &[value]).map(drop)
            }
        }
        Repeat::Join(separator) => {
            if is_string(c, current) {
                let joined = join(c, current, separator, value)?;
                put(c, destination, &field, joined)
            } else {
                put(c, destination, &field, value)
            }
        }
        Repeat::First => {
            if truthy_member(c, this, "joinDuplicateHeaders")? && !is_undefined(c, current) {
                let joined = join(c, current, ", ", value)?;
                put(c, destination, &field, joined)
            } else if is_undefined(c, current) {
                put(c, destination, &field, value)
            } else {
                Ok(())
            }
        }
    }
}

fn join(c: &mut Context<'_>, current: RootId, separator: &str, value: RootId) -> Outcome {
    let mut units = c.to_string_code_units(current)?;
    units.extend(separator.encode_utf16());
    units.extend(c.to_string_code_units(value)?);
    Ok(c.string_units_rooted(&units))
}

/// `_addHeaderLineDistinct(field, value, dest)`.
pub(super) fn add_header_line_distinct(
    c: &mut Context<'_>,
    field: RootId,
    value: RootId,
    destination: RootId,
) -> Result<(), RootedError> {
    let field = c.to_string(field)?.to_lowercase();
    let current = get(c, destination, &field)?;
    if c.truthy_rooted(current)? {
        call_method(c, current, "push", &[value]).map(drop)
    } else {
        let values = c.array_rooted(&[value])?;
        put(c, destination, &field, values)
    }
}
