//! Decoding a source map's `mappings` string (Node's `#parseMap`): base64 VLQ segments into
//! sorted-later generated and original positions.

use super::*;

/// One decoded mapping: its generated position and, unless it maps nothing, its source,
/// original position and name.
pub(super) struct Mapping {
    pub(super) line: f64,
    pub(super) column: f64,
    pub(super) origin: Option<[RootId; 4]>,
}

/// Base64 VLQ (source map v3): five value bits per digit, the sixth continues.
const VLQ_BASE_SHIFT: u32 = 5;
const VLQ_BASE_MASK: i32 = (1 << VLQ_BASE_SHIFT) - 1;
const VLQ_CONTINUATION_BIT: i32 = 1 << VLQ_BASE_SHIFT;
const BASE64_DIGITS: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Node's `StringCharIterator` over a mappings string's UTF-16 units.
struct Units<'a> {
    units: &'a [u16],
    position: usize,
}

impl Units<'_> {
    fn peek(&self) -> Option<u16> {
        self.units.get(self.position).copied()
    }
    fn next(&mut self) -> Option<u16> {
        let unit = self.peek();
        self.position += 1;
        unit
    }
    fn has_next(&self) -> bool {
        self.position < self.units.len()
    }
    fn separator(&self) -> bool {
        matches!(self.peek(), Some(unit) if unit == u16::from(b',') || unit == u16::from(b';'))
    }
    /// Node's `decodeVLQ`, with its int32 arithmetic; an unknown digit reads as zero.
    fn vlq(&mut self) -> f64 {
        let mut result = 0.0;
        let mut shift = 0u32;
        loop {
            let digit = self
                .next()
                .and_then(|unit| {
                    BASE64_DIGITS
                        .iter()
                        .position(|digit| u16::from(*digit) == unit)
                })
                .map_or(0, |digit| digit as i32);
            result += f64::from((digit & VLQ_BASE_MASK).wrapping_shl(shift));
            shift += VLQ_BASE_SHIFT;
            if digit & VLQ_CONTINUATION_BIT == 0 {
                break;
            }
        }
        let bits = quench_runtime::units::to_uint32(result);
        let magnitude = bits >> 1;
        if bits & 1 == 0 {
            f64::from(magnitude)
        } else {
            f64::from((-(f64::from(magnitude)) as i64 as i32) | i32::MIN)
        }
    }
}

/// The sources, names and running origin state that segments decode against.
struct Decoder {
    sources: Vec<RootId>,
    names: RootId,
    undefined: RootId,
    source_index: f64,
    source_line: f64,
    source_column: f64,
    name_index: f64,
    source: RootId,
}

impl Decoder {
    fn new(sources: Vec<RootId>, names: RootId, undefined: RootId) -> Self {
        let source = sources.first().copied().unwrap_or(undefined);
        Self {
            sources,
            names,
            undefined,
            source_index: 0.0,
            source_line: 0.0,
            source_column: 0.0,
            name_index: 0.0,
            source,
        }
    }

    fn source_at(&self, index: f64) -> Option<RootId> {
        if index >= 0.0 {
            self.sources.get(index as usize).copied()
        } else {
            None
        }
    }

    /// The source, original position and name a segment with an origin names.
    fn origin(
        &mut self,
        c: &mut Context<'_>,
        units: &mut Units<'_>,
    ) -> Result<[RootId; 4], RootedError> {
        let source_delta = units.vlq();
        if source_delta != 0.0 {
            self.source_index += source_delta;
            self.source = self.source_at(self.source_index).unwrap_or(self.undefined);
        }
        self.source_line += units.vlq();
        self.source_column += units.vlq();
        let mut name = self.undefined;
        if !units.separator() {
            self.name_index += units.vlq();
            if c.is_object_rooted(self.names)? {
                let key = c.number(self.name_index);
                name = c.get_property_rooted(self.names, key)?;
            }
        }
        let original_line = c.number(self.source_line);
        let original_column = c.number(self.source_column);
        Ok([self.source, original_line, original_column, name])
    }
}

/// Advance past the separators before the next segment, moving the generated position
/// across each `;`. `false` when no segment follows.
fn skip_to_segment(units: &mut Units<'_>, line: &mut f64, column: &mut f64) -> bool {
    if units.peek() == Some(u16::from(b',')) {
        units.next();
        return true;
    }
    while units.peek() == Some(u16::from(b';')) {
        *line += 1.0;
        *column = 0.0;
        units.next();
    }
    units.has_next()
}

/// Node's `#parseMap(map, line, column)`, appending to `mappings`.
pub(super) fn parse_map(
    c: &mut Context<'_>,
    map: RootId,
    mut line: f64,
    mut column: f64,
    mappings: &mut Vec<Mapping>,
) -> Result<(), RootedError> {
    let sources = get(c, map, "sources")?;
    let sources = c.array_like_values_rooted(sources)?;
    let names = get(c, map, "names")?;
    let text = get(c, map, "mappings")?;
    let units = c.to_string_code_units(text)?;
    let mut units = Units {
        units: &units,
        position: 0,
    };
    let undefined = c.undefined();
    let mut decoder = Decoder::new(sources, names, undefined);
    while skip_to_segment(&mut units, &mut line, &mut column) {
        column += units.vlq();
        if units.separator() {
            mappings.push(Mapping {
                line,
                column,
                origin: None,
            });
            continue;
        }
        let origin = decoder.origin(c, &mut units)?;
        mappings.push(Mapping {
            line,
            column,
            origin: Some(origin),
        });
    }
    Ok(())
}
