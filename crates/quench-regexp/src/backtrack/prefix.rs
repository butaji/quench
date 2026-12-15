//! The literal prefix a search scans for, and the units a prefix scan tests.
use super::*;

/// The ASCII units every match of `expr` begins with (`PrefixUnit`), whether matched
/// exactly or without case. Every unit compiles to one `Inst::Unit`, so a run whose start
/// the prefix scan found may begin after them (`Program::entry`).
pub(super) fn literal_prefix(expr: &Expr, flags: RegExpFlags, prefix: &mut Vec<PrefixUnit>) -> bool {
    match expr {
        Expr::Literal(value) if !flags.contains(RegExpFlags::IGNORE_CASE) && *value < ASCII_UNITS => {
            prefix.push(PrefixUnit {
                folded: *value as u8,
                case_bit: 0,
            });
            true
        }
        Expr::Literal(value) if *value < ASCII_UNITS => {
            // An ASCII subject holds only the literal's ASCII forms (`Beyond::ascii_mask`).
            let forms = Beyond::Literal {
                value: *value,
                unicode: flags.contains(RegExpFlags::UNICODE),
            }
            .ascii_mask();
            let Some(unit) = PrefixUnit::of(forms) else {
                return false;
            };
            prefix.push(unit);
            true
        }
        Expr::Sequence(parts) => {
            for part in parts {
                if !literal_prefix(part, flags, prefix) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}
/// The starts of a sequence's consuming matches: the union of each part's
/// (`consuming_starts`) up to its first part that cannot match empty, or up to an anchor
/// met after only empty parts, which adds its own position. Zero-width tests other than
/// anchors (word boundaries, lookarounds) leave the candidates to the parts that follow.
/// The flag tells whether the walk stopped there, rather than running past every part,
/// as a sequence that can match empty anywhere does.
pub(super) fn sequence_consuming_starts(
    parts: &[Expr],
    flags: RegExpFlags,
) -> Option<(Option<Starts>, bool)> {
    let mut found: Option<Starts> = None;
    let add = |found: &mut Option<Starts>, more: Starts| {
        *found = Some(match found.take() {
            Some(all) => all.union(more),
            None => more,
        });
    };
    for part in parts {
        if let Expr::Assertion(assertion) = part {
            if let Some(anchor) = Starts::of_anchor(*assertion, flags) {
                add(&mut found, anchor);
                return Some((found, true));
            }
            continue;
        }
        if matches!(part, Expr::Lookaround { .. }) {
            continue;
        }
        add(&mut found, consuming_starts(part, flags)?);
        if !nullable(part) {
            return Some((found, true));
        }
    }
    Some((found, false))
}

/// The bit in which an ASCII letter's two cases differ.
pub(super) const ASCII_CASE_BIT: u8 = 0x20;
/// The units in an ASCII set that one unit alone makes: matched without case.
const SINGLE_UNIT_SET: u32 = 1;
/// The units in an ASCII set of a letter and its other case.
const CASE_PAIR_SET: u32 = 2;

/// One unit of a literal prefix in an ASCII subject: the bytes that are `folded` once
/// `case_bit` is set in them. A letter matched without case has `ASCII_CASE_BIT`; a unit
/// with one ASCII form has none, so only `folded` itself matches.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PrefixUnit {
    pub(super) folded: u8,
    pub(super) case_bit: u8,
}

impl PrefixUnit {
    /// The unit whose ASCII forms are the members of `ascii`: one byte, or a letter's two
    /// cases. `None` for any other set, which no single folded byte describes.
    pub(super) fn of(ascii: u128) -> Option<Self> {
        let low = ascii.trailing_zeros() as u8;
        match ascii.count_ones() {
            SINGLE_UNIT_SET => Some(Self {
                folded: low,
                case_bit: 0,
            }),
            CASE_PAIR_SET if ascii == Self::case_pair(low) => Some(Self {
                folded: low | ASCII_CASE_BIT,
                case_bit: ASCII_CASE_BIT,
            }),
            _ => None,
        }
    }

    /// `low` and the unit `ASCII_CASE_BIT` above it, one bit per unit.
    pub(super) fn case_pair(low: u8) -> u128 {
        1u128 << low | 1u128 << (low | ASCII_CASE_BIT)
    }

    #[inline]
    pub(super) fn admits(self, unit: u8) -> bool {
        unit | self.case_bit == self.folded
    }

    /// The bytes it admits, one bit per unit.
    pub(super) fn ascii(self) -> u128 {
        1u128 << self.folded | 1u128 << (self.folded & !self.case_bit)
    }
}

/// The literal units every match begins with, searched for directly in an ASCII subject:
/// its bytes when they match exactly, else their folded forms (`PrefixUnit`).
pub(super) enum Prefix {
    Exact(LiteralFinder),
    /// A prefix matched without case: a scan for its `anchor`th unit, a caseless one where
    /// it has one, then a check of the others.
    Folded {
        units: Box<[PrefixUnit]>,
        anchor: usize,
        scan: StartBytes,
    },
}

impl Prefix {
    pub(super) fn of(units: &[PrefixUnit]) -> Option<Self> {
        if units.is_empty() {
            return None;
        }
        if units.iter().all(|unit| unit.case_bit == 0) {
            return Some(Self::Exact(literal_finder(
                &units.iter().map(|unit| unit.folded).collect::<Vec<_>>(),
            )));
        }
        let anchor = units
            .iter()
            .position(|unit| unit.case_bit == 0)
            .unwrap_or(0);
        Some(Self::Folded {
            units: units.into(),
            anchor,
            scan: StartBytes::of(units[anchor].ascii())?,
        })
    }

    /// The first position from `from` through `last` where `bytes` holds the prefix.
    #[inline(always)]
    pub(super) fn find(&self, bytes: &[u8], from: usize, last: usize) -> Option<usize> {
        match self {
            Self::Exact(finder) => {
                // A start after `last` is no answer, so the scan stops where such a match begins.
                let end = last.saturating_add(finder.needle().len()).min(bytes.len());
                bytes
                    .get(from..end)
                    .and_then(|window| finder.find(window))
                    .map(|offset| from + offset)
            }
            Self::Folded {
                units,
                anchor,
                scan,
            } => Self::find_folded(units, *anchor, *scan, bytes, from, last),
        }
    }

    #[inline(never)]
    pub(super) fn find_folded(
        units: &[PrefixUnit],
        anchor: usize,
        scan: StartBytes,
        bytes: &[u8],
        mut from: usize,
        last: usize,
    ) -> Option<usize> {
        while from <= last {
            let window = from + anchor;
            let start = window + scan.find(bytes.get(window..)?)? - anchor;
            if start > last {
                return None;
            }
            let candidate = bytes.get(start..start + units.len())?;
            if candidate
                .iter()
                .zip(units)
                .all(|(unit, prefix)| prefix.admits(*unit))
            {
                return Some(start);
            }
            from = start + 1;
        }
        None
    }
}
