//! The RegExp flags as one set, the single representation every stage shares.

use std::ops::BitOr;

/// A RegExp's flags (its [[OriginalFlags]]) as the set of letters they name. A valid flags
/// string names each letter at most once and nothing observes the order it was written in, so
/// the set is the whole fact. The bits are the snapshot and ahead-image encoding: write them
/// through `.0`, never through a second table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RegExpFlags(pub u8);

/// The text names a letter that is no flag, or one flag twice, or both `u` and `v`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlagError;

impl std::fmt::Display for FlagError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid regular expression flags")
    }
}

impl std::error::Error for FlagError {}

impl RegExpFlags {
    pub const HAS_INDICES: Self = Self(1 << 0);
    pub const GLOBAL: Self = Self(1 << 1);
    pub const IGNORE_CASE: Self = Self(1 << 2);
    pub const MULTILINE: Self = Self(1 << 3);
    pub const DOT_ALL: Self = Self(1 << 4);
    pub const UNICODE: Self = Self(1 << 5);
    pub const UNICODE_SETS: Self = Self(1 << 6);
    pub const STICKY: Self = Self(1 << 7);

    /// Each letter with its flag, in the order the `flags` getter spells them.
    const LETTERS: [(char, Self); 8] = [
        ('d', Self::HAS_INDICES),
        ('g', Self::GLOBAL),
        ('i', Self::IGNORE_CASE),
        ('m', Self::MULTILINE),
        ('s', Self::DOT_ALL),
        ('u', Self::UNICODE),
        ('v', Self::UNICODE_SETS),
        ('y', Self::STICKY),
    ];

    /// The set a flags string names: the one parser, rejecting unknown letters, repeats, and
    /// `u` with `v`.
    pub fn parse(text: &str) -> Result<Self, FlagError> {
        let mut flags = Self::default();
        for letter in text.chars() {
            let flag = Self::LETTERS
                .iter()
                .find(|(known, _)| *known == letter)
                .map(|(_, flag)| *flag)
                .ok_or(FlagError)?;
            if flags.contains(flag) {
                return Err(FlagError);
            }
            flags = flags | flag;
        }
        if flags.contains(Self::UNICODE) && flags.contains(Self::UNICODE_SETS) {
            return Err(FlagError);
        }
        Ok(flags)
    }

    /// The flags' letters in the order the `flags` getter spells them.
    pub fn to_source_string(self) -> String {
        Self::LETTERS
            .iter()
            .filter(|(_, flag)| self.contains(*flag))
            .map(|(letter, _)| *letter)
            .collect()
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Either Unicode mode: `u`, or `v` (unicodeSets).
    #[inline]
    pub const fn unicode_mode(self) -> bool {
        self.0 & (Self::UNICODE.0 | Self::UNICODE_SETS.0) != 0
    }
}

impl BitOr for RegExpFlags {
    type Output = Self;

    #[inline]
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}
