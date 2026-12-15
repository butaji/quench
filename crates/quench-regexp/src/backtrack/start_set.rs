//! A program's start set: where a match can begin, by its units, the subject's edges and the byte scans that find them.
use super::*;

/// Where a match can start: at the subject's start when `at_start`, at its end when
/// `at_end`, and wherever the unit there is in `units`. `only_at_start` is derived: no unit
/// and not the end admits a start, so the subject's start is the sole candidate and a search
/// need not scan for another.
pub(super) struct Starts {
    pub(super) at_start: bool,
    pub(super) at_end: bool,
    pub(super) units: UnitSet,
    pub(super) only_at_start: bool,
}

/// The haystack length below which a byte scan beats `memchr`'s vector setup.
pub(super) const SHORT_SCAN_BYTES: usize = 16;

/// The offset of the first `byte` in `haystack`: a plain loop over a short haystack, whose
/// few compares cost less than `memchr`'s dispatch and vector setup, else `memchr`.
#[inline(always)]
pub(super) fn find_byte(byte: u8, haystack: &[u8]) -> Option<usize> {
    if haystack.len() < SHORT_SCAN_BYTES {
        return haystack.iter().position(|&unit| unit == byte);
    }
    memchr::memchr(byte, haystack)
}

/// The most start units a scan finds with `memchr`, `memchr2` or `memchr3`.
pub(super) const START_SCAN_BYTES: usize = 3;
/// The count of a start set that holds one byte: a `memchr` of it alone.
const SINGLE_START_BYTE: usize = 1;
/// The count of a start set that holds two bytes: a `memchr2` of them.
const TWO_START_BYTES: usize = 2;
/// The most runs of consecutive ASCII start units a scan tests a block of units against at
/// once (`StartRanges`); a set of more runs is scanned unit by unit.
pub(super) const START_SCAN_RANGES: usize = 6;

/// The scan of an ASCII subject for its next start unit (`Program::scan`).
#[derive(Clone, Copy)]
pub(super) enum AsciiScan {
    /// No ASCII unit starts a match.
    Nothing,
    Bytes(StartBytes),
    Ranges(StartRanges),
    /// Unit by unit, through `MatchSet::table`.
    Table,
}

impl AsciiScan {
    /// The scan for the ASCII units in `ascii`.
    pub(super) fn of(ascii: u128) -> Self {
        if ascii == 0 {
            return Self::Nothing;
        }
        if let Some(bytes) = StartBytes::of(ascii) {
            return Self::Bytes(bytes);
        }
        StartRanges::of(ascii).map_or(Self::Table, Self::Ranges)
    }

    /// The offset in `haystack`, an ASCII subject's units, of its first unit in the scan's
    /// set, which `admits` tests unit by unit.
    #[inline(always)]
    pub(super) fn find(self, haystack: &[u8], admits: impl Fn(u8) -> bool) -> Option<usize> {
        match self {
            Self::Nothing => None,
            Self::Bytes(bytes) => bytes.find(haystack),
            Self::Ranges(ranges) => ranges.find(haystack, admits),
            Self::Table => haystack.iter().position(|unit| admits(*unit)),
        }
    }
}

/// Up to `START_SCAN_RANGES` runs `low..=high` of consecutive ASCII start units, which a scan
/// tests a block of units against with one comparison pair per run.
#[derive(Clone, Copy)]
pub(super) struct StartRanges {
    pub(super) low: [u8; START_SCAN_RANGES],
    pub(super) high: [u8; START_SCAN_RANGES],
    pub(super) count: usize,
}

/// The units a block scan tests at once: one SSE2 register.
pub(super) const SCAN_BLOCK: usize = 16;

impl StartRanges {
    pub(super) fn of(ascii: u128) -> Option<Self> {
        let mut ranges = Self {
            low: [0; START_SCAN_RANGES],
            high: [0; START_SCAN_RANGES],
            count: 0,
        };
        // Each step takes the lowest run of set bits, then clears it: adding the run's
        // lowest bit carries through the whole run.
        let mut rest = ascii;
        while rest != 0 {
            if ranges.count == START_SCAN_RANGES {
                return None;
            }
            let low = rest.trailing_zeros();
            let length = (rest >> low).trailing_ones();
            ranges.low[ranges.count] = low as u8;
            ranges.high[ranges.count] = (low + length - 1) as u8;
            ranges.count += 1;
            rest &= rest.wrapping_add(rest.isolate_lowest_one());
        }
        Some(ranges)
    }

    /// The offset of `haystack`'s first unit in a range, `table` deciding the units after the
    /// last whole block.
    pub(super) fn find(self, haystack: &[u8], admits: impl Fn(u8) -> bool) -> Option<usize> {
        if haystack.len() < SCAN_BLOCK {
            return haystack.iter().position(|unit| admits(*unit));
        }
        #[cfg(target_arch = "x86_64")]
        return self.find_blocks(haystack);
        #[cfg(not(target_arch = "x86_64"))]
        haystack.iter().position(|unit| admits(*unit))
    }
}

/// One to `START_SCAN_BYTES` bytes a match can start with.
#[derive(Clone, Copy)]
pub(super) struct StartBytes {
    pub(super) bytes: [u8; START_SCAN_BYTES],
    pub(super) count: usize,
}

impl StartBytes {
    pub(super) fn of(ascii: u128) -> Option<Self> {
        let count = ascii.count_ones() as usize;
        if count == 0 || count > START_SCAN_BYTES {
            return None;
        }
        let mut bytes = [0; START_SCAN_BYTES];
        for (slot, unit) in bytes
            .iter_mut()
            .zip((0..ASCII_UNITS).filter(|unit| ascii >> unit & 1 != 0))
        {
            *slot = unit as u8;
        }
        Some(Self { bytes, count })
    }

    /// The offset in `haystack` of its first byte among these.
    #[inline(always)]
    pub(super) fn find(self, haystack: &[u8]) -> Option<usize> {
        let [first, second, third] = self.bytes;
        match self.count {
            SINGLE_START_BYTE => find_byte(first, haystack),
            TWO_START_BYTES => memchr::memchr2(first, second, haystack),
            _ => memchr::memchr3(first, second, third, haystack),
        }
    }
}

impl Starts {
    pub(super) fn new(at_start: bool, at_end: bool, units: UnitSet) -> Self {
        let only_at_start = units.is_empty() && !at_end;
        Self {
            at_start,
            at_end,
            units,
            only_at_start,
        }
    }

    /// Only the position `assertion` admits as a whole match's start, for an assertion that
    /// holds at one end of the subject alone: `^` and `$` outside multiline mode, `\A`, `\z`.
    pub(super) fn of_anchor(assertion: Assertion, flags: RegExpFlags) -> Option<Self> {
        let never = || UnitSet::new(Beyond::Never);
        match assertion {
            Assertion::Start if !flags.contains(RegExpFlags::MULTILINE) => Some(Self::new(true, false, never())),
            Assertion::StartBuffer => Some(Self::new(true, false, never())),
            Assertion::End if !flags.contains(RegExpFlags::MULTILINE) => Some(Self::new(false, true, never())),
            Assertion::EndBuffer => Some(Self::new(false, true, never())),
            _ => None,
        }
    }

    /// No position: the starts of an expression that never consumes a unit.
    pub(super) fn none() -> Self {
        Self::new(false, false, UnitSet::new(Beyond::Never))
    }

    pub(super) fn union(self, other: Self) -> Self {
        Self::new(
            self.at_start || other.at_start,
            self.at_end || other.at_end,
            self.units.union(other.units),
        )
    }
}

/// `Starts` a program tests positions against: its units as a `MatchSet`.
pub(super) struct MatchStarts {
    pub(super) at_start: bool,
    pub(super) at_end: bool,
    pub(super) units: MatchSet,
}

impl From<Starts> for MatchStarts {
    fn from(starts: Starts) -> Self {
        Self {
            at_start: starts.at_start,
            at_end: starts.at_end,
            units: starts.units.into(),
        }
    }
}

impl MatchStarts {
    #[inline(always)]
    pub(super) fn admits<T: Text + ?Sized>(&self, text: &T, position: usize) -> bool {
        (self.at_start && position == 0)
            || if position < text.len() {
                self.units.contains(text.unit(position))
            } else {
                self.at_end && position == text.len()
            }
    }
}
