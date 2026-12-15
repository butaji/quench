//! The lookahead a program tests at its candidate starts: the units its next matches begin with.
use super::*;

/// The most units a `Lookahead` tests.
pub(super) const LOOKAHEAD_UNITS: usize = 8;

/// The scanned starts a search tests against its `Lookahead` before it gives up on the
/// scan and runs `Lookahead::find` over the rest.
pub(super) const LOOKAHEAD_SCAN_MISSES: usize = 4;
/// The fewest units a lookahead tests: one unit is what the start scan already finds.
pub(super) const MIN_LOOKAHEAD_UNITS: usize = 2;

/// The mask of an ASCII unit's bits.
pub(super) const ASCII_MAX_UNIT: u8 = 0x7f;

/// The ASCII units each of the first `length` units of every match can be, as a bit per
/// position for each ASCII unit: `table[unit] >> position & 1` is set where `unit` may be the
/// match's unit at that position. A start whose units fail it cannot begin a match, so an
/// ASCII subject's search skips it without a run (V8's quick check reads such masks too).
pub(super) struct Lookahead {
    pub(super) table: [u8; ASCII_UNITS as usize],
    pub(super) length: usize,
}

impl Lookahead {
    /// The lookahead of `expr`'s matches, when it tests more than the first unit, which the
    /// start scan already finds.
    pub(super) fn of(expr: &Expr, flags: RegExpFlags) -> Option<Box<Self>> {
        let mut units = Vec::new();
        lookahead_units(expr, flags, &mut units)?;
        units.truncate(LOOKAHEAD_UNITS);
        if units.len() < MIN_LOOKAHEAD_UNITS || units[1..].iter().all(|set| *set == u128::MAX) {
            return None;
        }
        let mut table = [0u8; ASCII_UNITS as usize];
        for (position, set) in units.iter().enumerate() {
            for (unit, bits) in table.iter_mut().enumerate() {
                if set >> unit & 1 != 0 {
                    *bits |= 1 << position;
                }
            }
        }
        Some(Box::new(Self {
            table,
            length: units.len(),
        }))
    }

    /// The first start from `from` through `last` in `bytes`, an ASCII subject, that
    /// `admits` passes, by Shift-And: bit `position` of `state` is set after a unit where
    /// the units before it, through it, fit the first `position + 1` positions.
    pub(super) fn find(&self, bytes: &[u8], from: usize, last: usize) -> Option<usize> {
        let accept = 1u8 << (self.length - 1);
        let end = bytes.len().min(last.saturating_add(self.length));
        let mut state = 0u8;
        for (offset, unit) in bytes.get(from..end)?.iter().enumerate() {
            state = (state << 1 | 1) & self.table[usize::from(*unit & ASCII_MAX_UNIT)];
            if state & accept != 0 {
                return Some(from + offset + 1 - self.length);
            }
        }
        None
    }

    /// Whether the units of `bytes`, an ASCII subject, from `start` can begin a match: each
    /// of the first `length` is one its position admits, and the subject holds them all.
    #[inline(always)]
    pub(super) fn admits(&self, bytes: &[u8], start: usize) -> bool {
        let Some(units) = bytes.get(start..start + self.length) else {
            return false;
        };
        units.iter().enumerate().all(|(position, unit)| {
            self.table
                .get(usize::from(*unit))
                .is_some_and(|bits| bits >> position & 1 != 0)
        })
    }
}
