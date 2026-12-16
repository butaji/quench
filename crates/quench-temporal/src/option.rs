//! The closed option values Temporal and Intl read from JavaScript strings. Each enum has one
//! spelling table; parsing and naming both read it.

/// Fractional-second digits a time string shows at millisecond, microsecond and nanosecond precision.
use crate::units::MILLISECOND_DIGITS;
const MICROSECOND_DIGITS: usize = 6;
const NANOSECOND_DIGITS: usize = 9;

/// A closed set of option values, each selected by one or more spellings.
///
/// The first spelling of a variant is its canonical name; later spellings are aliases.
pub trait OptionEnum: Copy + Eq + 'static {
    /// Every spelling with the variant it selects.
    const SPELLINGS: &'static [(&'static str, Self)];
    /// Every variant, in declaration order.
    const VARIANTS: &'static [Self];

    /// The variant `text` selects, or `None` when `text` is not one of its spellings.
    fn from_spelling(text: &str) -> Option<Self> {
        Self::SPELLINGS
            .iter()
            .find(|(spelling, _)| *spelling == text)
            .map(|(_, value)| *value)
    }

    /// The canonical spelling of this variant.
    fn name(self) -> &'static str {
        Self::SPELLINGS
            .iter()
            .find(|(_, value)| *value == self)
            .map(|(spelling, _)| *spelling)
            .unwrap_or_default()
    }
}

/// Declares an option enum and its `OptionEnum` spelling table from one list.
#[macro_export]
macro_rules! option_enum {
    ($(#[$meta:meta])* $vis:vis enum $name:ident {
        $($variant:ident = [$($spelling:literal),+ $(,)?]),+ $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        $vis enum $name {
            $($variant),+
        }

        impl $crate::OptionEnum for $name {
            const SPELLINGS: &'static [(&'static str, Self)] = &[
                $($(($spelling, Self::$variant),)+)+
            ];
            const VARIANTS: &'static [Self] = &[$(Self::$variant),+];
        }
    };
}

option_enum! {
    /// How a value is rounded to a multiple of an increment.
    pub enum RoundingMode {
        Ceil = ["ceil"],
        Floor = ["floor"],
        Expand = ["expand"],
        Trunc = ["trunc"],
        HalfCeil = ["halfCeil"],
        HalfFloor = ["halfFloor"],
        HalfExpand = ["halfExpand"],
        HalfTrunc = ["halfTrunc"],
        HalfEven = ["halfEven"],
    }
}

option_enum! {
    /// Whether an out-of-range calendar field is clamped to the range or rejected.
    pub enum Overflow {
        Constrain = ["constrain"],
        Reject = ["reject"],
    }
}

option_enum! {
    /// A unit a Temporal time string rounds to: from a minute down to a nanosecond.
    pub enum StringUnit {
        Minute = ["minute", "minutes"],
        Second = ["second", "seconds"],
        Millisecond = ["millisecond", "milliseconds"],
        Microsecond = ["microsecond", "microseconds"],
        Nanosecond = ["nanosecond", "nanoseconds"],
    }
}

impl StringUnit {
    /// The length of the unit in nanoseconds.
    pub fn nanoseconds(self) -> i128 {
        use crate::units::{
            NANOSECONDS_PER_MICROSECOND, NANOSECONDS_PER_MILLISECOND, NANOSECONDS_PER_MINUTE,
            NANOSECONDS_PER_SECOND,
        };
        match self {
            Self::Minute => NANOSECONDS_PER_MINUTE,
            Self::Second => NANOSECONDS_PER_SECOND,
            Self::Millisecond => NANOSECONDS_PER_MILLISECOND,
            Self::Microsecond => NANOSECONDS_PER_MICROSECOND,
            Self::Nanosecond => 1,
        }
    }

    /// The fractional-second digits a time string shows at this precision.
    pub fn fraction_digits(self) -> usize {
        match self {
            Self::Minute | Self::Second => 0,
            Self::Millisecond => MILLISECOND_DIGITS,
            Self::Microsecond => MICROSECOND_DIGITS,
            Self::Nanosecond => NANOSECOND_DIGITS,
        }
    }
}

option_enum! {
    /// A calendar or clock unit, largest first. Declaration order is the unit ordering.
    pub enum TemporalUnit {
        Year = ["year", "years"],
        Month = ["month", "months"],
        Week = ["week", "weeks"],
        Day = ["day", "days"],
        Hour = ["hour", "hours"],
        Minute = ["minute", "minutes"],
        Second = ["second", "seconds"],
        Millisecond = ["millisecond", "milliseconds"],
        Microsecond = ["microsecond", "microseconds"],
        Nanosecond = ["nanosecond", "nanoseconds"],
    }
}

impl TemporalUnit {
    /// The length of a fixed-length unit in nanoseconds, or `None` for calendar units.
    pub fn nanoseconds(self) -> Option<i128> {
        use crate::units::{
            DAYS_PER_WEEK, NANOSECONDS_PER_DAY, NANOSECONDS_PER_HOUR, NANOSECONDS_PER_MICROSECOND,
            NANOSECONDS_PER_MILLISECOND, NANOSECONDS_PER_MINUTE, NANOSECONDS_PER_SECOND,
        };
        Some(match self {
            Self::Year | Self::Month => return None,
            Self::Week => DAYS_PER_WEEK * NANOSECONDS_PER_DAY,
            Self::Day => NANOSECONDS_PER_DAY,
            Self::Hour => NANOSECONDS_PER_HOUR,
            Self::Minute => NANOSECONDS_PER_MINUTE,
            Self::Second => NANOSECONDS_PER_SECOND,
            Self::Millisecond => NANOSECONDS_PER_MILLISECOND,
            Self::Microsecond => NANOSECONDS_PER_MICROSECOND,
            Self::Nanosecond => 1,
        })
    }

    /// The largest rounding increment of a time unit, from a day down to a nanosecond: its coarser
    /// neighbour's length over its own length. `None` for calendar units.
    pub fn increment_limit(self) -> Option<i128> {
        Some(match self {
            Self::Year | Self::Month | Self::Week => return None,
            Self::Day => 1,
            Self::Hour => 24,
            Self::Minute | Self::Second => 60,
            Self::Millisecond | Self::Microsecond | Self::Nanosecond => 1_000,
        })
    }
}
