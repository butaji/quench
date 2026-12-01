use crate::intl_prelude::*;
use crate::temporal_date::{self, IsoDate};

pub(super) const MAX_CALENDAR_DIFFERENCE_ROUNDING_INCREMENT: i128 = 100_000_000;
const MAX_PLAIN_DATE_TIME_ROUNDING_INCREMENT: f64 = 1_000_000_000.0;
const MAX_HOUR_INCREMENT: f64 = 24.0;
const MAX_MINUTE_INCREMENT: f64 = 60.0;
const MAX_SECOND_INCREMENT: f64 = 60.0;
const MAX_SUBSECOND_INCREMENT: f64 = 1_000.0;
const TIME_UNIT_COUNT: usize = 6;

use crate::temporal_date_arithmetic::{
    DAYS_PER_WEEK, DURATION_DAYS_FIELD, DURATION_HOURS_FIELD, DURATION_MONTHS_FIELD,
    DURATION_RECORD_FIELDS, DURATION_WEEKS_FIELD, DURATION_YEARS_FIELD, NANOS_PER_DAY,
    TIME_UNIT_NANOSECOND_SCALES,
};
use crate::temporal_date_difference::MONTHS_PER_YEAR;

mod calendar;

use self::calendar::TemporalDateTimeCalendarVm;
const UNITS: [&str; 10] = [
    "year",
    "month",
    "week",
    "day",
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
const ROUNDING_MODES: [&str; 9] = [
    "ceil",
    "floor",
    "expand",
    "halfCeil",
    "halfFloor",
    "halfEven",
    "halfExpand",
    "halfTrunc",
    "trunc",
];

struct DifferenceOptions {
    largest: &'static str,
    smallest: &'static str,
    increment: i128,
    rounding_mode: String,
}

#[derive(Clone, Copy)]
pub(super) enum DifferenceDomain {
    PlainDateTime,
    ZonedDateTime,
}

/// A date and its wall-clock time, as `[hour, minute, second, millisecond, microsecond, nanosecond]`.
type DateTime = (IsoDate, [u32; 6]);

#[quench_macros::ext(TemporalDateTimeDifferenceVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (left, right, calendar) = self.plain_date_time_pair(p, this, args)?;
        let options =
            self.difference_options(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        if !matches!(calendar.as_str(), "iso8601" | "gregory")
            && matches!(options.largest, "year" | "month")
            && left.1 == right.1
            && options.smallest == "nanosecond"
            && options.increment == 1
            && options.rounding_mode == "trunc"
        {
            return self.calendar_date_time_difference(
                p,
                native,
                (left, right),
                &calendar,
                options.largest,
            );
        }
        self.balance_date_time_difference(p, native, left, right, &options)
    }

    /// The difference of two date-times, balanced into time or calendar units.
    fn balance_date_time_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        left: DateTime,
        right: DateTime,
        options: &DifferenceOptions,
    ) -> Result<Value, JsError> {
        let direction = if native == Native::TemporalPlainDateTimeSince {
            -1_i128
        } else {
            1_i128
        };
        let left_total = datetime_nanos(left.0, left.1);
        let right_total = datetime_nanos(right.0, right.1);
        let signed_total = (right_total - left_total) * direction;
        let sign = signed_total.signum();
        let receiver_is_end = left_total >= right_total;
        let mut fields = [0.0; DURATION_RECORD_FIELDS];
        if options.largest_rank() >= unit_rank("hour") {
            self.balance_time_difference(signed_total, options, &mut fields)?;
        } else {
            self.balance_calendar_difference(
                p,
                left,
                right,
                sign,
                receiver_is_end,
                options,
                &mut fields,
            )?;
        }
        self.make_temporal_duration(p, fields)
    }

    /// The two date-times a difference is taken between, and the calendar they share.
    fn plain_date_time_pair(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<(DateTime, DateTime, String), JsError> {
        let constructor = self.temporal_plain_date_time_constructor(p)?;
        let other = self.temporal_plain_date_time_from(
            p,
            constructor,
            &[args.first().copied().unwrap_or(Value::UNDEFINED)],
        )?;
        let (left_date, left_time, left_calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let (right_date, right_time, right_calendar) =
            self.temporal_plain_date_time_slots(p, other)?;
        if left_calendar != right_calendar {
            return Err(self.range_error(p, "Calendar mismatch".into()));
        }
        Ok((
            (left_date, left_time),
            (right_date, right_time),
            left_calendar,
        ))
    }

    /// A whole-month or whole-year difference of two dates in a non-ISO calendar.
    fn calendar_date_time_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        (left, right): (DateTime, DateTime),
        calendar: &str,
        largest: &str,
    ) -> Result<Value, JsError> {
        let largest_unit = if largest == "year" {
            quench_intl::CalendarDifferenceUnit::Years
        } else {
            quench_intl::CalendarDifferenceUnit::Months
        };
        let difference = quench_intl::calendar_date_difference(
            (left.0.year, left.0.month, left.0.day),
            (right.0.year, right.0.month, right.0.day),
            calendar,
            largest_unit,
            if native == Native::TemporalPlainDateTimeSince {
                quench_intl::CalendarDifferenceDirection::Since
            } else {
                quench_intl::CalendarDifferenceDirection::Until
            },
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime difference".into()))?;
        let mut fields = [0.0; DURATION_RECORD_FIELDS];
        fields[DURATION_YEARS_FIELD] = difference.0 as f64;
        fields[DURATION_MONTHS_FIELD] = difference.1 as f64;
        fields[DURATION_WEEKS_FIELD] = difference.2 as f64;
        fields[DURATION_DAYS_FIELD] = difference.3 as f64;
        self.make_temporal_duration(p, fields)
    }

    fn difference_options(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<DifferenceOptions, JsError> {
        if value.is_undefined() {
            return Ok(DifferenceOptions::default());
        }
        if !self.is_object_like(value) {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let largest = self.difference_unit_option(p, value, "largestUnit", true)?;
        let increment = self.difference_increment_option(p, value)?;
        let rounding_mode = self.difference_rounding_mode_option(p, value)?;
        if !ROUNDING_MODES.contains(&rounding_mode.as_str()) {
            return Err(self.range_error(p, "Invalid roundingMode".into()));
        }
        let smallest = self.difference_unit_option(p, value, "smallestUnit", false)?;
        let smallest = smallest.unwrap_or("nanosecond");
        let largest = match largest {
            Some("auto") | None if unit_rank(smallest) < unit_rank("day") => smallest,
            Some("auto") | None => "day",
            Some(unit) => unit,
        };
        if unit_rank(smallest) < unit_rank(largest) {
            return Err(self.range_error(p, "smallestUnit larger than largestUnit".into()));
        }
        if !difference_increment_is_valid(increment, smallest, DifferenceDomain::PlainDateTime) {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        Ok(DifferenceOptions {
            largest,
            smallest,
            increment: increment as i128,
            rounding_mode,
        })
    }

    fn difference_increment_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<f64, JsError> {
        let increment_atom = self.intern_atom("roundingIncrement");
        let increment_value = self.get_property(p, value, increment_atom)?;
        if increment_value.is_undefined() {
            return Ok(1.0);
        }
        Ok(self.to_number(p, increment_value)?.trunc())
    }

    fn difference_rounding_mode_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        let mode_atom = self.intern_atom("roundingMode");
        let mode_value = self.get_property(p, value, mode_atom)?;
        if mode_value.is_undefined() {
            return Ok("trunc".to_owned());
        }
        self.to_string(p, mode_value)
    }

    fn difference_unit_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
        allow_auto: bool,
    ) -> Result<Option<&'static str>, JsError> {
        let atom = self.intern_atom(name);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(None);
        }
        let value = self.to_string(p, value)?;
        let value = value.strip_suffix('s').unwrap_or(&value);
        if allow_auto && value == "auto" {
            return Ok(Some("auto"));
        }
        UNITS
            .iter()
            .copied()
            .find(|unit| *unit == value)
            .map(Some)
            .ok_or_else(|| self.range_error(p, format!("Invalid {name}")))
    }

    fn balance_time_difference(
        &mut self,
        total: i128,
        options: &DifferenceOptions,
        fields: &mut [f64; DURATION_RECORD_FIELDS],
    ) -> Result<(), JsError> {
        let quantum = unit_nanos(options.smallest) * options.increment;
        let rounded =
            quench_temporal::round_temporal_nanoseconds(total, quantum, &options.rounding_mode)
                * quantum;
        let sign = rounded.signum();
        let mut remainder = rounded.unsigned_abs() as i128;
        let mut values = [0_i128; TIME_UNIT_COUNT];
        for (index, scale) in TIME_UNIT_NANOSECOND_SCALES.into_iter().enumerate() {
            values[index] = remainder / scale;
            remainder %= scale;
        }
        let first_unit = unit_rank(options.largest) - unit_rank("hour");
        if first_unit > 0 {
            values[first_unit] += values[..first_unit]
                .iter()
                .zip(TIME_UNIT_NANOSECOND_SCALES.iter().take(first_unit))
                .map(|(value, scale)| value.saturating_mul(*scale))
                .sum::<i128>()
                / TIME_UNIT_NANOSECOND_SCALES[first_unit];
            values[..first_unit].fill(0);
        }
        for (index, value) in values.into_iter().enumerate() {
            fields[DURATION_HOURS_FIELD + index] = (value * sign) as f64;
        }
        Ok(())
    }
}

pub(super) fn difference_increment_is_valid(
    increment: f64,
    smallest: &str,
    domain: DifferenceDomain,
) -> bool {
    if !increment.is_finite() || increment < 1.0 {
        return false;
    }
    let maximum = match smallest {
        "year" | "week" | "day" => {
            let maximum = match domain {
                DifferenceDomain::PlainDateTime => MAX_PLAIN_DATE_TIME_ROUNDING_INCREMENT,
                DifferenceDomain::ZonedDateTime => {
                    MAX_CALENDAR_DIFFERENCE_ROUNDING_INCREMENT as f64
                }
            };
            return increment <= maximum;
        }
        "month" => MONTHS_PER_YEAR as f64,
        "hour" => MAX_HOUR_INCREMENT,
        "minute" => MAX_MINUTE_INCREMENT,
        "second" => MAX_SECOND_INCREMENT,
        _ => MAX_SUBSECOND_INCREMENT,
    };
    increment < maximum && maximum % increment == 0.0
}

impl DifferenceOptions {
    fn largest_rank(&self) -> usize {
        unit_rank(self.largest)
    }
}

impl Default for DifferenceOptions {
    fn default() -> Self {
        Self {
            largest: "day",
            smallest: "nanosecond",
            increment: 1,
            rounding_mode: "trunc".into(),
        }
    }
}

fn unit_rank(unit: &str) -> usize {
    UNITS
        .iter()
        .position(|candidate| *candidate == unit)
        .unwrap_or(usize::MAX)
}

fn unit_nanos(unit: &str) -> i128 {
    match unit {
        "day" => NANOS_PER_DAY,
        "hour" | "minute" | "second" | "millisecond" | "microsecond" | "nanosecond" => {
            TIME_UNIT_NANOSECOND_SCALES[unit_rank(unit) - unit_rank("hour")]
        }
        _ => 1,
    }
}

fn time_nanos(time: [u32; 6]) -> i128 {
    time.iter()
        .zip(TIME_UNIT_NANOSECOND_SCALES)
        .map(|(value, scale)| i128::from(*value) * scale)
        .sum()
}

fn datetime_nanos(date: IsoDate, time: [u32; 6]) -> i128 {
    i128::from(temporal_date::days_from_iso_date(date)) * NANOS_PER_DAY + time_nanos(time)
}

fn shift_months_clamped(date: IsoDate, months: i128) -> Option<IsoDate> {
    let mut shifted = temporal_date::shift_iso_months(date, months)?;
    shifted.day = shifted
        .day
        .min(temporal_date::iso_days_in_month(shifted.year, shifted.month as i32)? as u32);
    Some(shifted)
}
