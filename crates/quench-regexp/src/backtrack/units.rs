//! The sets of units a test or a start admits: an ASCII table, the ranges beyond it, and `Beyond`.
use super::*;

/// A set of units: exact for ASCII by bitmap, and by `beyond` for any other unit.
pub(super) struct UnitSet {
    pub(super) ascii: u128,
    pub(super) beyond: Beyond,
}

/// The ASCII units of a mask as machine words, derived for the sets a program matches with
/// (`MatchSet`): a test of an ASCII unit loads its word and shifts it, where a shift of the
/// 128-bit mask takes several instructions. The set algebra that builds those sets keeps
/// only the mask. A flag per unit had cost 128 bytes a set, and sets were the largest part
/// of a compiled pattern (V8-v7 RegExp's 237 patterns: 123 of 312 KiB, x86_64, 2026-10-24).
#[derive(Clone, Copy)]
pub(super) struct AsciiTable(pub(super) [u64; ASCII_TABLE_WORDS]);

/// The words of an `AsciiTable`, one bit per ASCII unit.
pub(super) const ASCII_TABLE_WORDS: usize = (ASCII_UNITS / u64::BITS) as usize;

impl AsciiTable {
    /// Whether `unit`, a byte of an ASCII subject, is in the set; masked to ASCII, so the
    /// word index needs no bounds check.
    #[inline(always)]
    pub(super) fn contains(&self, unit: u8) -> bool {
        let unit = u32::from(unit & ASCII_MAX as u8);
        self.0[(unit / u64::BITS) as usize] >> (unit % u64::BITS) & 1 != 0
    }
}

pub(super) fn ascii_table(ascii: u128) -> AsciiTable {
    AsciiTable(std::array::from_fn(|word| {
        (ascii >> (word as u32 * u64::BITS)) as u64
    }))
}

/// A set a program's instructions test units against: the set with its `AsciiTable`.
pub(super) struct MatchSet {
    pub(super) table: AsciiTable,
    /// A byte per unit of an ASCII subject, for the scan of a repeat (`run_end`): a load
    /// and a compare a unit, where the bit table takes a shift, a load and a bit test. Only
    /// a set a `UnitRepeat` scans has one (`Program::compile`): inline in every set it made
    /// prismjs's ~2,600 sets 0.5 -> 3.7 MB (+1.2 MB max RSS).
    pub(super) bytes: Option<Box<[bool; 256]>>,
    pub(super) beyond: Beyond,
}

impl From<UnitSet> for MatchSet {
    fn from(set: UnitSet) -> Self {
        Self {
            table: ascii_table(set.ascii),
            bytes: None,
            beyond: set.beyond,
        }
    }
}

impl MatchSet {
    #[inline(always)]
    pub(super) fn contains(&self, value: u32) -> bool {
        if value < ASCII_UNITS {
            self.table.contains(value as u8)
        } else {
            self.beyond.matches(value)
        }
    }
}

/// How a `UnitSet` decides a unit past ASCII.
#[derive(Clone)]
pub(super) enum Beyond {
    Never,
    /// Either set's test.
    Either(Box<[Beyond; 2]>),
    Dot {
        dot_all: bool,
    },
    Literal {
        value: u32,
        unicode: bool,
    },
    /// Boxed: a class past ASCII that is not plain ranges is rare, and inline it had made
    /// every `Beyond`, and so every match set, 16 bytes larger.
    Class {
        class: Box<ClassExpr>,
        ignore_case: bool,
        unicode: bool,
    },
    /// A class of characters and ranges matched exactly: its members as sorted, disjoint
    /// inclusive ranges, which `negative` complements.
    Ranges {
        ranges: Box<[(u32, u32)]>,
        negative: bool,
    },
}

/// `ranges` as sorted, disjoint inclusive ranges: overlapping and adjacent ones joined.
pub(super) fn coalesced_ranges(mut ranges: Vec<(u32, u32)>) -> Box<[(u32, u32)]> {
    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for (min, max) in ranges {
        match merged.last_mut() {
            Some(last) if min <= last.1.saturating_add(1) => last.1 = last.1.max(max),
            _ => merged.push((min, max)),
        }
    }
    merged.into_boxed_slice()
}

impl UnitSet {
    /// The set of the ASCII units in `ascii` and the units past ASCII `beyond` admits.
    pub(super) fn of(ascii: u128, beyond: Beyond) -> Self {
        Self { ascii, beyond }
    }

    /// The set of both: their tests are moved, not copied, as a fold over an alternation's
    /// branches would otherwise copy the growing test once per branch.
    pub(super) fn union(self, other: Self) -> Self {
        let beyond = match (self.beyond, other.beyond) {
            (Beyond::Never, beyond) | (beyond, Beyond::Never) => beyond,
            // Two sets of exact member ranges are one: a fold over an alternation of classes
            // tests one sorted range list rather than every branch's.
            (
                Beyond::Ranges {
                    ranges: left,
                    negative: false,
                },
                Beyond::Ranges {
                    ranges: right,
                    negative: false,
                },
            ) => Beyond::Ranges {
                ranges: coalesced_ranges(left.iter().chain(right.iter()).copied().collect()),
                negative: false,
            },
            (left, right) => Beyond::Either(Box::new([left, right])),
        };
        Self::of(self.ascii | other.ascii, beyond)
    }

    pub(super) fn new(beyond: Beyond) -> Self {
        Self::of(beyond.ascii_mask(), beyond)
    }

    /// Whether no unit is in the set.
    pub(super) fn is_empty(&self) -> bool {
        self.ascii == 0 && self.beyond.is_never()
    }
}

impl Beyond {
    /// The test `class` makes of a unit: a union of characters and ranges without case
    /// folding is its member ranges, derived once; any other class tests its items.
    pub(super) fn class(class: &ClassExpr, ignore_case: bool, unicode: bool) -> Self {
        let mut ranges = Vec::with_capacity(class.items.len());
        let plain = !ignore_case
            && matches!(class.kind, ClassKind::Union)
            && class.items.iter().all(|item| match *item {
                ClassItem::Character(character) => {
                    ranges.push((character, character));
                    true
                }
                ClassItem::Range(min, max) => {
                    ranges.push((min, max));
                    true
                }
                _ => false,
            });
        if !plain {
            return Self::Class {
                class: Box::new(class.clone()),
                ignore_case,
                unicode,
            };
        }
        Self::Ranges {
            ranges: coalesced_ranges(ranges),
            negative: class.negative,
        }
    }

    /// The ASCII units the test admits, one bit per unit: derived from the ranges where the
    /// test is exact ranges, and by testing each ASCII unit otherwise.
    pub(super) fn ascii_mask(&self) -> u128 {
        match self {
            Self::Never => 0,
            Self::Either(either) => either
                .iter()
                .fold(0, |bits, beyond| bits | beyond.ascii_mask()),
            Self::Ranges { ranges, negative } => {
                let members = ranges
                    .iter()
                    .take_while(|(min, _)| *min < ASCII_UNITS)
                    .fold(0u128, |bits, &(min, max)| bits | range_ascii_mask(min, max));
                if *negative {
                    !members
                } else {
                    members
                }
            }
            Self::Literal { value, unicode } => folded_ascii_mask(*value, *unicode),
            Self::Class {
                class,
                ignore_case,
                unicode,
            } => class_ascii_mask(class, *ignore_case, *unicode),
            _ => (0..ASCII_UNITS)
                .filter(|value| self.matches(*value))
                .fold(0u128, |bits, value| bits | 1 << value),
        }
    }

    /// Whether the test rejects every unit by construction.
    pub(super) fn is_never(&self) -> bool {
        match self {
            Self::Never => true,
            Self::Either(either) => either.iter().all(Self::is_never),
            _ => false,
        }
    }

    pub(super) fn matches(&self, value: u32) -> bool {
        match self {
            Self::Never => false,
            Self::Either(either) => either.iter().any(|beyond| beyond.matches(value)),
            Self::Dot { dot_all } => *dot_all || !is_line_terminator(value),
            Self::Literal {
                value: literal,
                unicode,
            } => equal(*literal, value, true, *unicode),
            Self::Class {
                class,
                ignore_case,
                unicode,
            } => class_matches(class, value, *ignore_case, *unicode),
            Self::Ranges { ranges, negative } => {
                let after = ranges.partition_point(|(min, _)| *min <= value);
                let member = after != 0 && value <= ranges[after - 1].1;
                member != *negative
            }
        }
    }
}
