//! Runtime-independent calendrical algorithms shared by both Quench engines.

mod duration;
mod duration_total;
mod offset;
mod rounding;
mod timezone_aliases;

/// Calendar and clock unit facts every Temporal and Date operation shares.
pub mod units {
    pub const NANOSECONDS_PER_MILLISECOND: i128 = 1_000_000;
    pub const NANOSECONDS_PER_SECOND: i128 = 1_000_000_000;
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

pub use duration::parse_duration;
pub use duration_total::{relative_duration_nanoseconds, total_duration};
pub use offset::{
    offset_minutes, offset_seconds, offset_sign, valid_date_time_offset, valid_string_offset,
    valid_timezone_offset,
};
pub use rounding::round_temporal_nanoseconds;
use timezone_aliases::TIMEZONE_ALIASES;

pub fn timezone_primary_name(text: &str) -> &str {
    TIMEZONE_ALIASES
        .iter()
        .find_map(|&(alias, primary)| (alias == text).then_some(primary))
        .unwrap_or(text)
}

const DAYS_PER_400_YEAR_CYCLE: i64 = 146_097;
const YEARS_PER_GREGORIAN_CYCLE: i64 = 400;
const ISO_EPOCH_OFFSET_DAYS: i64 = 719_468;
const DAYS_PER_COMMON_YEAR: i64 = 365;
const DAYS_PER_4_YEAR_CYCLE: i64 = 1_460;
const DAYS_PER_CENTURY: i64 = 36_524;
const DAYS_BEFORE_LAST_400_YEAR_DAY: i64 = 146_096;
const DAYS_PER_MONTH_TRANSFORM_CYCLE: i64 = 153;
const MONTH_TRANSFORM_DIVISOR: i64 = 5;
const ISO_MONTHS_PER_YEAR: i64 = 12;
use units::ISO_DAYS_PER_WEEK;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IsoDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn is_leap_year(year: i32) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

pub fn days_in_month(year: i32, month: u32) -> Option<u32> {
    Some(match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    })
}

/// Add calendar units, regulate the day, then add weeks and days. Bounds on
/// Temporal values belong to the caller, rather than intermediate ISO dates.
pub fn add_iso_date(
    date: IsoDate,
    (years, months, weeks, days): (i64, i64, i64, i64),
    constrain: bool,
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
    let day = if constrain {
        date.day.min(last_day)
    } else if date.day <= last_day {
        date.day
    } else {
        return None;
    };
    let days = weeks.checked_mul(ISO_DAYS_PER_WEEK)?.checked_add(days)?;
    civil_from_days(days_from_civil(IsoDate { year, month, day }).checked_add(days)?)
}

pub fn days_from_civil(date: IsoDate) -> i64 {
    let year = i64::from(date.year) - i64::from(date.month <= 2);
    let era = year.div_euclid(YEARS_PER_GREGORIAN_CYCLE);
    let year_of_era = year - era * YEARS_PER_GREGORIAN_CYCLE;
    let adjusted_month = i64::from(date.month) + if date.month > 2 { -3 } else { 9 };
    let day_of_year = (DAYS_PER_MONTH_TRANSFORM_CYCLE * adjusted_month + 2)
        / MONTH_TRANSFORM_DIVISOR
        + i64::from(date.day)
        - 1;
    let day_of_era =
        year_of_era * DAYS_PER_COMMON_YEAR + year_of_era / 4 - year_of_era / 100 + day_of_year;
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
    let day_of_year =
        day_of_era - (DAYS_PER_COMMON_YEAR * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (MONTH_TRANSFORM_DIVISOR * day_of_year + 2) / DAYS_PER_MONTH_TRANSFORM_CYCLE;
    let day = u32::try_from(
        day_of_year - (DAYS_PER_MONTH_TRANSFORM_CYCLE * month_part + 2) / MONTH_TRANSFORM_DIVISOR
            + 1,
    )
    .ok()?;
    let month = u32::try_from(month_part + if month_part < 10 { 3 } else { -9 }).ok()?;
    let year = year + i32::from(month <= 2);
    Some(IsoDate { year, month, day })
}
