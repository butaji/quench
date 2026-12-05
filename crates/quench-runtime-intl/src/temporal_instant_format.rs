use crate::intl_prelude::*;

use crate::temporal_instant_difference::NANOSECONDS_PER_HOUR;
use crate::temporal_instant_difference::NANOSECONDS_PER_MICROSECOND;
use crate::temporal_instant_difference::NANOSECONDS_PER_MINUTE;
use crate::temporal_instant_difference::{read_option, read_string_option};
use quench_runtime::units::NANOSECONDS_PER_DAY;
use quench_runtime::units::NANOSECONDS_PER_MILLISECOND;
use quench_runtime::units::NANOSECONDS_PER_SECOND;
const SUBSECOND_COMPONENTS_PER_UNIT: u32 = 1_000;
pub(crate) const MAX_FRACTIONAL_SECOND_DIGITS: usize = 9;
pub(crate) const DECIMAL_RADIX: i128 = 10;
const FRACTION_DIGITS_PER_UNIT_STEP: usize = 3;
use crate::temporal_plain_time::{MINUTES_PER_HOUR, SECONDS_PER_MINUTE};
const TIME_STRING_UNITS: [(&str, i128); 5] = [
    ("minute", NANOSECONDS_PER_MINUTE),
    ("second", NANOSECONDS_PER_SECOND),
    ("millisecond", NANOSECONDS_PER_MILLISECOND),
    ("microsecond", NANOSECONDS_PER_MICROSECOND),
    ("nanosecond", 1),
];
pub(crate) const CALENDAR_NAME_OPTIONS: [&str; 4] = ["auto", "always", "never", "critical"];

pub(super) struct TemporalStringOptions {
    fractional_second_digits: Option<usize>,
    rounding_mode: String,
    smallest_unit: Option<String>,
    calendar_name: String,
    pub(super) time_zone: Option<String>,
}

impl TemporalStringOptions {
    fn quantum(&self) -> Option<i128> {
        self.smallest_unit
            .as_deref()
            .and_then(|unit| TIME_STRING_UNITS.iter().find(|(name, _)| *name == unit))
            .map(|(_, scale)| *scale)
            .or_else(|| {
                self.fractional_second_digits
                    .map(|digits| DECIMAL_RADIX.pow((MAX_FRACTIONAL_SECOND_DIGITS - digits) as u32))
            })
    }

    fn output_digits(&self) -> Option<usize> {
        self.smallest_unit
            .as_deref()
            .and_then(|unit| TIME_STRING_UNITS.iter().position(|(name, _)| *name == unit))
            .map(|index| index.saturating_sub(1) * FRACTION_DIGITS_PER_UNIT_STEP)
            .or(self.fractional_second_digits)
    }
}

pub(super) fn read_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
    show_calendar: bool,
) -> Result<TemporalStringOptions, JsError> {
    if value.is_undefined() {
        return Ok(TemporalStringOptions {
            fractional_second_digits: None,
            rounding_mode: "trunc".into(),
            smallest_unit: None,
            calendar_name: "auto".into(),
            time_zone: None,
        });
    }
    if !vm.is_object_like(value) {
        return Err(vm.type_error(p, "Options must be an object".into()));
    }
    read_object_options(vm, p, value, show_calendar)
}

/// Reads the string options of an options object, which the caller has checked to be one.
fn read_object_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
    show_calendar: bool,
) -> Result<TemporalStringOptions, JsError> {
    let calendar_name = if show_calendar {
        read_string_option(vm, p, value, "calendarName")?.unwrap_or_else(|| "auto".into())
    } else {
        "auto".into()
    };
    let fractional_second_digits = read_fractional_second_digits(vm, p, value)?;
    let rounding_mode =
        read_string_option(vm, p, value, "roundingMode")?.unwrap_or_else(|| "trunc".into());
    let smallest_unit = read_string_option(vm, p, value, "smallestUnit")?
        .map(|unit| unit.strip_suffix('s').unwrap_or(&unit).to_owned());
    let time_zone = read_time_zone_option(vm, p, value, show_calendar)?;
    validate_string_options(
        vm,
        p,
        &calendar_name,
        &rounding_mode,
        smallest_unit.as_deref(),
    )?;
    Ok(TemporalStringOptions {
        fractional_second_digits,
        rounding_mode,
        smallest_unit,
        calendar_name,
        time_zone,
    })
}

fn read_fractional_second_digits(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
) -> Result<Option<usize>, JsError> {
    let fractional_value = read_option(vm, p, options, "fractionalSecondDigits")?;
    if fractional_value.is_undefined() {
        Ok(None)
    } else if fractional_value.as_number().is_some() {
        let digits = vm.to_number(p, fractional_value)?.floor();
        if !digits.is_finite() || !(0.0..=MAX_FRACTIONAL_SECOND_DIGITS as f64).contains(&digits) {
            return Err(vm.range_error(p, "Invalid fractionalSecondDigits".into()));
        }
        Ok(Some(digits as usize))
    } else {
        let digits = vm.to_string(p, fractional_value)?;
        if digits != "auto" {
            return Err(vm.range_error(p, "Invalid fractionalSecondDigits".into()));
        }
        Ok(None)
    }
}

fn read_time_zone_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    show_calendar: bool,
) -> Result<Option<String>, JsError> {
    if show_calendar {
        return Ok(None);
    }
    let time_zone = read_option(vm, p, options, "timeZone")?;
    (!time_zone.is_undefined())
        .then(|| vm.temporal_timezone_id(p, time_zone))
        .transpose()
}

fn validate_string_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    calendar_name: &str,
    rounding_mode: &str,
    smallest_unit: Option<&str>,
) -> Result<(), JsError> {
    if !CALENDAR_NAME_OPTIONS.contains(&calendar_name) {
        return Err(vm.range_error(p, "Invalid calendarName".into()));
    }
    if !crate::temporal_instant_round::MODES.contains(&rounding_mode) {
        return Err(vm.range_error(p, "Invalid roundingMode".into()));
    }
    if smallest_unit.is_some_and(|unit| !TIME_STRING_UNITS.iter().any(|(name, _)| *name == unit)) {
        return Err(vm.range_error(p, "Invalid smallestUnit".into()));
    }
    Ok(())
}

pub(super) fn format_temporal_datetime(
    total_nanoseconds: i128,
    options: &TemporalStringOptions,
    calendar: Option<&str>,
    suffix: &str,
) -> Option<String> {
    let (day_number, time) = rounded_day_and_time(total_nanoseconds, options)?;
    let days = i64::try_from(day_number).ok()?;
    let date = quench_temporal::civil_from_days(days)?;
    crate::temporal_date::checked_iso_date(date.year, date.month as i32, date.day as i32)?;
    let hour = time / NANOSECONDS_PER_HOUR;
    let minute = time / NANOSECONDS_PER_MINUTE % MINUTES_PER_HOUR;
    let second = time / NANOSECONDS_PER_SECOND % SECONDS_PER_MINUTE;
    let nanosecond = (time % NANOSECONDS_PER_SECOND) as u32;
    if !crate::temporal_plain_date_time_conversion::is_within_bounds(
        (date.year, date.month, date.day),
        [
            hour as i32,
            minute as i32,
            second as i32,
            (nanosecond / NANOSECONDS_PER_MILLISECOND as u32) as i32,
            (nanosecond / NANOSECONDS_PER_MICROSECOND as u32 % SUBSECOND_COMPONENTS_PER_UNIT)
                as i32,
            (nanosecond % NANOSECONDS_PER_MICROSECOND as u32) as i32,
        ],
    ) {
        return None;
    }
    let clock = clock_text(hour, minute, second, nanosecond, options);
    Some(format!(
        "{}T{clock}{suffix}{}",
        crate::temporal_date::format_iso_date(date.year, date.month, date.day),
        calendar_annotation(options, calendar)
    ))
}

/// The day number and the time of day after rounding to the requested quantum.
fn rounded_day_and_time(
    total_nanoseconds: i128,
    options: &TemporalStringOptions,
) -> Option<(i128, i128)> {
    let day_number = total_nanoseconds.div_euclid(NANOSECONDS_PER_DAY);
    let time = total_nanoseconds.rem_euclid(NANOSECONDS_PER_DAY);
    let rounded_time = options.quantum().map_or(time, |quantum| {
        quench_temporal::round_temporal_nanoseconds(time, quantum, &options.rounding_mode) * quantum
    });
    if rounded_time >= NANOSECONDS_PER_DAY {
        Some((
            day_number.checked_add(1)?,
            rounded_time - NANOSECONDS_PER_DAY,
        ))
    } else {
        Some((day_number, rounded_time))
    }
}

fn clock_text(
    hour: i128,
    minute: i128,
    second: i128,
    nanosecond: u32,
    options: &TemporalStringOptions,
) -> String {
    let smallest_unit = options.smallest_unit.as_deref();
    if matches!(smallest_unit, Some("minute")) {
        return format!("{hour:02}:{minute:02}");
    }
    let fraction = if matches!(smallest_unit, Some("second")) {
        String::new()
    } else if let Some(digits) = options.output_digits() {
        fixed_fraction(nanosecond, digits)
    } else {
        trimmed_fraction(nanosecond)
    };
    format!("{hour:02}:{minute:02}:{second:02}{fraction}")
}

fn calendar_annotation(options: &TemporalStringOptions, calendar: Option<&str>) -> String {
    let calendar = calendar.filter(|_| {
        options.calendar_name == "always"
            || options.calendar_name == "critical"
            || options.calendar_name == "auto" && calendar.is_some_and(|id| id != "iso8601")
    });
    calendar.map_or_else(String::new, |calendar| {
        let critical = if options.calendar_name == "critical" {
            "!"
        } else {
            ""
        };
        format!("[{critical}u-ca={calendar}]")
    })
}

fn fixed_fraction(nanosecond: u32, digits: usize) -> String {
    if digits == 0 {
        return String::new();
    }
    let fraction = format!("{nanosecond:09}");
    format!(".{}", &fraction[..digits])
}

fn trimmed_fraction(nanosecond: u32) -> String {
    let fraction = format!("{nanosecond:09}");
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        String::new()
    } else {
        format!(".{fraction}")
    }
}
