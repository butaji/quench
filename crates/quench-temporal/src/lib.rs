//! Runtime-independent calendrical algorithms shared by both Quench engines.

mod calendar_id;
mod direction;
mod duration;
mod duration_total;
mod offset;
mod option;
mod rounding;
mod timezone_aliases;

/// Calendar and clock unit facts every Temporal and Date operation shares.
pub mod units {
    pub const DECIMAL_RADIX: u32 = 10;
    /// Decimal fractional digits of a millisecond.
    pub const MILLISECOND_DIGITS: usize = 3;
    pub const NANOSECONDS_PER_MILLISECOND: i128 = 1_000_000;
    pub const NANOSECONDS_PER_SECOND: i128 = 1_000_000_000;
    pub const NANOSECONDS_PER_MINUTE: i128 = 60_000_000_000;
    pub const NANOSECONDS_PER_HOUR: i128 = 3_600_000_000_000;
    pub const NANOSECONDS_PER_MICROSECOND: i128 = 1_000;
    /// `NANOSECONDS_PER_SECOND` as a JavaScript number.
    pub const NANOSECONDS_PER_SECOND_F64: f64 = NANOSECONDS_PER_SECOND as f64;
    pub const NANOSECONDS_PER_DAY: i128 = 86_400_000_000_000;
    pub const SECONDS_PER_MINUTE: i32 = 60;
    pub const DAYS_PER_WEEK: i128 = 7;
    pub const ISO_DAYS_PER_WEEK: i64 = 7;
    /// `Number.MAX_SAFE_INTEGER`, the one fact every width below derives from.
    pub const MAX_SAFE_INTEGER_U64: u64 = (1 << f64::MANTISSA_DIGITS) - 1;
    /// `Number.MAX_SAFE_INTEGER` as an `i128`.
    pub const MAX_SAFE_INTEGER_I128: i128 = MAX_SAFE_INTEGER_U64 as i128;
    /// `Number.MAX_SAFE_INTEGER` as a JavaScript number.
    pub const MAX_SAFE_INTEGER: f64 = MAX_SAFE_INTEGER_U64 as f64;
    /// Half-way rounding compares twice a remainder against its increment.
    pub const ROUNDING_TIE_FACTOR: i128 = 2;
}

pub use calendar_id::CalendarId;
pub use direction::{Arithmetic, DifferenceDirection};
pub use duration::parse_duration;
pub use duration_total::{relative_duration_nanoseconds, total_duration};
pub use offset::{
    offset_minutes, offset_seconds, offset_sign, valid_date_time_offset, valid_string_offset,
    valid_timezone_offset,
};
pub use option::{OptionEnum, Overflow, RoundingMode, StringUnit, TemporalUnit};
pub use rounding::round_temporal_nanoseconds;
use timezone_aliases::TIMEZONE_ALIASES;

pub fn timezone_primary_name(text: &str) -> &str {
    TIMEZONE_ALIASES
        .iter()
        .find_map(|&(alias, primary)| (alias == text).then_some(primary))
        .unwrap_or(text)
}

/// Years between leap-year candidates in the Julian four-year rule.
const YEARS_PER_LEAP_CYCLE: i64 = 4;
/// Years in a century; a century year is leap only when divisible by 400.
const YEARS_PER_CENTURY: i64 = 100;
/// Years after which the Gregorian leap pattern repeats exactly.
const YEARS_PER_GREGORIAN_CYCLE: i64 = 400;
/// Days in a non-leap year.
const DAYS_PER_COMMON_YEAR: i64 = 365;
/// Days in four years without their leap day, the divisor of the 4-year correction.
const DAYS_PER_4_YEAR_CYCLE: i64 = YEARS_PER_LEAP_CYCLE * DAYS_PER_COMMON_YEAR;
/// Days in a century: 365 per year plus its 24 leap days (the century year is not leap).
const DAYS_PER_CENTURY: i64 =
    YEARS_PER_CENTURY * DAYS_PER_COMMON_YEAR + YEARS_PER_CENTURY / YEARS_PER_LEAP_CYCLE - 1;
/// Days in one Gregorian 400-year cycle: 365 per year plus its 97 leap days.
const DAYS_PER_400_YEAR_CYCLE: i64 = YEARS_PER_GREGORIAN_CYCLE * DAYS_PER_COMMON_YEAR
    + YEARS_PER_GREGORIAN_CYCLE / YEARS_PER_LEAP_CYCLE
    - YEARS_PER_GREGORIAN_CYCLE / YEARS_PER_CENTURY
    + 1;
/// Divisor of the 400-year correction in `civil_from_days`: one less than a full cycle.
const DAYS_BEFORE_LAST_400_YEAR_DAY: i64 = DAYS_PER_400_YEAR_CYCLE - 1;
/// Days from 0000-03-01 to 1970-01-01, the epoch of the March-based day count.
const ISO_EPOCH_OFFSET_DAYS: i64 = 719_468;
/// Days in the five-month block March to July, which repeats in the day-of-year table.
const DAYS_PER_MONTH_TRANSFORM_CYCLE: i64 = 153;
/// Months in one `DAYS_PER_MONTH_TRANSFORM_CYCLE` block.
const MONTH_TRANSFORM_DIVISOR: i64 = 5;
/// Rounding phase that aligns the 153-day month table with the start of the March-based year.
const MONTH_TRANSFORM_PHASE: i64 = 2;
/// Month number of March, the first month of the March-based year.
const MARCH: i64 = 3;
/// Month number of February, the last month of the March-based year.
const FEBRUARY: i64 = MARCH - 1;
/// Months in a calendar year.
const ISO_MONTHS_PER_YEAR: i64 = 12;
/// March-based month index where January begins; smaller indices are March to December.
const MONTHS_FROM_MARCH_TO_DECEMBER: i64 = ISO_MONTHS_PER_YEAR - FEBRUARY;
/// Days in each month of a common year, indexed by `month - 1`.
const DAYS_IN_MONTH: [u32; ISO_MONTHS_PER_YEAR as usize] =
    [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
use units::ISO_DAYS_PER_WEEK;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IsoDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn is_leap_year(year: i32) -> bool {
    let year = i64::from(year);
    year.rem_euclid(YEARS_PER_LEAP_CYCLE) == 0
        && (year.rem_euclid(YEARS_PER_CENTURY) != 0
            || year.rem_euclid(YEARS_PER_GREGORIAN_CYCLE) == 0)
}

pub fn days_in_month(year: i32, month: u32) -> Option<u32> {
    let index = usize::try_from(month.checked_sub(1)?).ok()?;
    let leap_day = u32::from(i64::from(month) == FEBRUARY && is_leap_year(year));
    Some(*DAYS_IN_MONTH.get(index)? + leap_day)
}

/// Add calendar units, regulate the day, then add weeks and days. Bounds on
/// Temporal values belong to the caller, rather than intermediate ISO dates.
pub fn add_iso_date(
    date: IsoDate,
    (years, months, weeks, days): (i64, i64, i64, i64),
    overflow: Overflow,
) -> Option<IsoDate> {
    if !(1..=days_in_month(date.year, date.month)?).contains(&date.day) {
        return None;
    }
    let month_index = i64::from(date.year)
        .checked_add(years)?
        .checked_mul(ISO_MONTHS_PER_YEAR)?
        .checked_add(i64::from(date.month) - 1)?
        .checked_add(months)?;
    let year = i32::try_from(month_index.div_euclid(ISO_MONTHS_PER_YEAR)).ok()?;
    let month = u32::try_from(month_index.rem_euclid(ISO_MONTHS_PER_YEAR)).ok()? + 1;
    let last_day = days_in_month(year, month)?;
    let day = match overflow {
        Overflow::Constrain => date.day.min(last_day),
        Overflow::Reject if date.day <= last_day => date.day,
        Overflow::Reject => return None,
    };
    let days = weeks.checked_mul(ISO_DAYS_PER_WEEK)?.checked_add(days)?;
    civil_from_days(days_from_civil(IsoDate { year, month, day }).checked_add(days)?)
}

/// Whether `text` is made only of ASCII decimal digits (vacuously true when empty).
pub fn all_digits(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `text` is exactly `width` ASCII decimal digits.
pub fn fixed_digits(text: &str, width: usize) -> bool {
    text.len() == width && all_digits(text)
}

pub fn days_from_civil(date: IsoDate) -> i64 {
    let month = i64::from(date.month);
    let year = i64::from(date.year) - i64::from(month <= FEBRUARY);
    let era = year.div_euclid(YEARS_PER_GREGORIAN_CYCLE);
    let year_of_era = year - era * YEARS_PER_GREGORIAN_CYCLE;
    let adjusted_month = month
        + if month > FEBRUARY {
            -MARCH
        } else {
            ISO_MONTHS_PER_YEAR - MARCH
        };
    let day_of_year = (DAYS_PER_MONTH_TRANSFORM_CYCLE * adjusted_month + MONTH_TRANSFORM_PHASE)
        / MONTH_TRANSFORM_DIVISOR
        + i64::from(date.day)
        - 1;
    let day_of_era = year_of_era * DAYS_PER_COMMON_YEAR + year_of_era / YEARS_PER_LEAP_CYCLE
        - year_of_era / YEARS_PER_CENTURY
        + day_of_year;
    era * DAYS_PER_400_YEAR_CYCLE + day_of_era - ISO_EPOCH_OFFSET_DAYS
}

pub fn civil_from_days(days: i64) -> Option<IsoDate> {
    let adjusted_days = days.checked_add(ISO_EPOCH_OFFSET_DAYS)?;
    let era = adjusted_days.div_euclid(DAYS_PER_400_YEAR_CYCLE);
    let day_of_era = adjusted_days - era * DAYS_PER_400_YEAR_CYCLE;
    let year_of_era = (day_of_era - day_of_era / DAYS_PER_4_YEAR_CYCLE
        + day_of_era / DAYS_PER_CENTURY
        - day_of_era / DAYS_BEFORE_LAST_400_YEAR_DAY)
        / DAYS_PER_COMMON_YEAR;
    let year = i32::try_from(year_of_era + era * YEARS_PER_GREGORIAN_CYCLE).ok()?;
    let day_of_year = day_of_era
        - (DAYS_PER_COMMON_YEAR * year_of_era + year_of_era / YEARS_PER_LEAP_CYCLE
            - year_of_era / YEARS_PER_CENTURY);
    let month_part = (MONTH_TRANSFORM_DIVISOR * day_of_year + MONTH_TRANSFORM_PHASE)
        / DAYS_PER_MONTH_TRANSFORM_CYCLE;
    let day = u32::try_from(
        day_of_year
            - (DAYS_PER_MONTH_TRANSFORM_CYCLE * month_part + MONTH_TRANSFORM_PHASE)
                / MONTH_TRANSFORM_DIVISOR
            + 1,
    )
    .ok()?;
    let month = month_part
        + if month_part < MONTHS_FROM_MARCH_TO_DECEMBER {
            MARCH
        } else {
            MARCH - ISO_MONTHS_PER_YEAR
        };
    let year = year + i32::from(month <= FEBRUARY);
    let month = u32::try_from(month).ok()?;
    Some(IsoDate { year, month, day })
}
