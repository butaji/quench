use crate::intl_prelude::*;
use crate::temporal_date::{self, IsoDate};

use crate::temporal_date_arithmetic::{
    DURATION_DAYS_FIELD, DURATION_MONTHS_FIELD, DURATION_RECORD_FIELDS, DURATION_WEEKS_FIELD,
    DURATION_YEARS_FIELD,
};
use options::{
    DateDifferenceOptions, ParsedOption, parse_date_unit, validate_date_difference_options,
    year_month_difference_settings,
};
use rounding::{
    DateRoundingMode, is_trunc, parse_date_rounding_mode, round_date_difference, round_date_scalar,
    without_negative_zero,
};

mod options;
pub(crate) mod rounding;

pub(crate) const MONTHS_PER_YEAR: i128 = 12;
const DAYS_PER_WEEK: i64 = 7;
const MIN_ISO_YEAR_MONTH: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DateUnit {
    Auto,
    Year,
    Month,
    Week,
    Day,
}

impl DateUnit {
    /// Whether the unit is counted in calendar months (a year is twelve of them).
    fn counts_months(self) -> bool {
        matches!(self, DateUnit::Year | DateUnit::Month)
    }
}

fn calendar_difference_unit(largest: DateUnit) -> quench_intl::CalendarDifferenceUnit {
    if largest == DateUnit::Year {
        quench_intl::CalendarDifferenceUnit::Years
    } else {
        quench_intl::CalendarDifferenceUnit::Months
    }
}

/// Whether a PlainDate difference is counted in the calendar's own months and years.
fn plain_date_difference_uses_calendar(calendar: &str, settings: &DateDifferenceOptions) -> bool {
    !matches!(calendar, "iso8601" | "gregory")
        && settings.largest.counts_months()
        && matches!(settings.smallest, DateUnit::Auto | DateUnit::Day)
        && settings.increment == 1.0
        && is_trunc(settings.rounding_mode)
}

fn calendar_difference_direction(is_since: bool) -> quench_intl::CalendarDifferenceDirection {
    if is_since {
        quench_intl::CalendarDifferenceDirection::Since
    } else {
        quench_intl::CalendarDifferenceDirection::Until
    }
}

#[quench_macros::ext(TemporalDateDifferenceVm)]
impl Vm {
    pub(super) fn temporal_plain_year_month_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        start: (i32, u32, u32),
        end: (i32, u32, u32),
        calendar: String,
        options: Value,
    ) -> Result<Value, JsError> {
        let settings = self.year_month_difference_options(p, options)?;
        if !matches!(calendar.as_str(), "iso8601" | "gregory")
            && settings.largest.counts_months()
            && settings.smallest == DateUnit::Month
            && settings.increment == 1.0
            && is_trunc(settings.rounding_mode)
        {
            return self.calendar_year_month_difference(
                p,
                native,
                start,
                end,
                &calendar,
                settings.largest,
            );
        }
        let total = year_month_total_months(start, end, native);
        if total != 0.0 && settings.increment > f64::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)
        {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        let (years, months) = year_month_difference_fields(total, &settings);
        let (years, months) = (without_negative_zero(years), without_negative_zero(months));
        self.validate_year_month_difference_target(p, (start.0, start.1), total, years, months)?;
        let mut fields = [0.0; DURATION_RECORD_FIELDS];
        fields[DURATION_YEARS_FIELD] = years;
        fields[DURATION_MONTHS_FIELD] = months;
        self.make_temporal_duration(p, fields)
    }

    fn calendar_year_month_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        start: (i32, u32, u32),
        end: (i32, u32, u32),
        calendar: &str,
        largest: DateUnit,
    ) -> Result<Value, JsError> {
        let difference = quench_intl::calendar_date_difference(
            start,
            end,
            calendar,
            calendar_difference_unit(largest),
            calendar_difference_direction(native == Native::TemporalPlainYearMonthSince),
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth difference".into()))?;
        let mut fields = [0.0; DURATION_RECORD_FIELDS];
        fields[DURATION_YEARS_FIELD] = difference.0 as f64;
        fields[DURATION_MONTHS_FIELD] = difference.1 as f64;
        self.make_temporal_duration(p, fields)
    }

    fn year_month_difference_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<DateDifferenceOptions, JsError> {
        if options.is_undefined() {
            return Ok(DateDifferenceOptions::YEAR_MONTH);
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let largest = self.date_unit_option(p, options, "largestUnit")?;
        let increment = self.date_increment_option(p, options)?;
        let rounding_mode = self.date_rounding_mode_option(p, options)?;
        let smallest = self.date_unit_option(p, options, "smallestUnit")?;
        year_month_difference_settings(self, p, largest, smallest, increment, rounding_mode)
    }

    fn validate_year_month_difference_target(
        &mut self,
        p: &ResidualProgram,
        start: (i32, u32),
        total: f64,
        years: f64,
        months: f64,
    ) -> Result<(), JsError> {
        if total == 0.0 {
            return Ok(());
        }
        if start.0 == crate::temporal_date::MIN_ISO_YEAR && start.1 == MIN_ISO_YEAR_MONTH {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        let target = i128::from(start.0) * i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)
            + i128::from(start.1 - 1)
            + (years * f64::from(crate::temporal_date::ISO_MONTHS_PER_YEAR) + months) as i128;
        let year =
            i32::try_from(target.div_euclid(i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)))
                .map_err(|_| self.range_error(p, "Invalid PlainYearMonth".into()))?;
        let month =
            i32::try_from(target.rem_euclid(i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)))
                .map_err(|_| self.range_error(p, "Invalid PlainYearMonth".into()))?
                + 1;
        if crate::temporal_date::checked_iso_date(year, month, 1).is_none() {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        Ok(())
    }

    pub(super) fn temporal_plain_date_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (start, end, calendar) = self.plain_date_pair(p, this, args)?;
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let settings = self.plain_date_difference_options(p, options)?;
        if plain_date_difference_uses_calendar(&calendar, &settings) {
            return self.calendar_date_difference(
                p,
                native,
                start,
                end,
                &calendar,
                settings.largest,
            );
        }
        let mut fields = iso_date_difference(start, end, settings.largest)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate difference".into()))?;
        let date_sign = (temporal_date::days_from_iso_date(end)
            - temporal_date::days_from_iso_date(start))
        .signum() as f64;
        let is_since = native == Native::TemporalPlainDateSince;
        if is_since {
            fields
                .iter_mut()
                .filter(|value| **value != 0.0)
                .for_each(|value| *value = -*value);
        }
        let duration_sign = if is_since { -date_sign } else { date_sign };
        round_date_difference(start, end, &mut fields, &settings, date_sign, duration_sign);
        self.make_temporal_duration(p, fields)
    }

    fn plain_date_pair(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<(IsoDate, IsoDate, String), JsError> {
        let constructor = self.temporal_plain_date_constructor(p)?;
        let other_args = [args.first().copied().unwrap_or(Value::UNDEFINED)];
        let other = self.temporal_plain_date_from(p, constructor, &other_args)?;
        let this = self.temporal_plain_date_slots(p, this)?;
        let other = self.temporal_plain_date_slots(p, other)?;
        if this.3 != other.3 {
            return Err(self.range_error(p, "Calendar mismatch".into()));
        }
        let calendar = this.3.clone();
        Ok((to_iso_date(this), to_iso_date(other), calendar))
    }

    fn calendar_date_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        start: IsoDate,
        end: IsoDate,
        calendar: &str,
        largest: DateUnit,
    ) -> Result<Value, JsError> {
        let difference = quench_intl::calendar_date_difference(
            (start.year, start.month, start.day),
            (end.year, end.month, end.day),
            calendar,
            calendar_difference_unit(largest),
            calendar_difference_direction(native == Native::TemporalPlainDateSince),
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDate difference".into()))?;
        let mut fields = [0.0; DURATION_RECORD_FIELDS];
        fields[DURATION_YEARS_FIELD] = difference.0 as f64;
        fields[DURATION_MONTHS_FIELD] = difference.1 as f64;
        fields[DURATION_WEEKS_FIELD] = difference.2 as f64;
        fields[DURATION_DAYS_FIELD] = difference.3 as f64;
        self.make_temporal_duration(p, fields)
    }

    fn plain_date_difference_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<DateDifferenceOptions, JsError> {
        if options.is_undefined() {
            return Ok(DateDifferenceOptions::DATE);
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Options must be an object".into()));
        }
        let largest = self.date_unit_option(p, options, "largestUnit")?;
        let increment = self.date_increment_option(p, options)?;
        let rounding_mode = self.date_rounding_mode_option(p, options)?;
        let smallest = self.date_unit_option(p, options, "smallestUnit")?;
        validate_date_difference_options(self, p, largest, smallest, increment, rounding_mode)
    }

    fn date_unit_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<ParsedOption<DateUnit>, JsError> {
        let atom = self.intern_atom(name);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(ParsedOption::Missing);
        }
        let name = self.to_string(p, value)?;
        Ok(match parse_date_unit(&name) {
            Some(unit) => ParsedOption::Valid(unit),
            None => ParsedOption::Invalid,
        })
    }

    fn date_increment_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<f64, JsError> {
        let atom = self.intern_atom("roundingIncrement");
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(1.0);
        }
        Ok(self.to_number(p, value)?.trunc())
    }

    fn date_rounding_mode_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<ParsedOption<DateRoundingMode>, JsError> {
        let atom = self.intern_atom("roundingMode");
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(ParsedOption::Missing);
        }
        let mode = self.to_string(p, value)?;
        Ok(match parse_date_rounding_mode(&mode) {
            Some(mode) => ParsedOption::Valid(mode),
            None => ParsedOption::Invalid,
        })
    }
}

/// The signed number of months from `start` to `end`, negated for `since`.
fn year_month_total_months(start: (i32, u32, u32), end: (i32, u32, u32), native: Native) -> f64 {
    let direction = if native == Native::TemporalPlainYearMonthSince {
        -1.0
    } else {
        1.0
    };
    ((end.0 - start.0) * crate::temporal_date::ISO_MONTHS_PER_YEAR + end.1 as i32 - start.1 as i32)
        as f64
        * direction
}

fn year_month_difference_fields(total_months: f64, settings: &DateDifferenceOptions) -> (f64, f64) {
    if settings.smallest == DateUnit::Year {
        return (
            round_date_scalar(
                total_months / MONTHS_PER_YEAR as f64,
                settings.increment,
                settings.rounding_mode,
            ),
            0.0,
        );
    }
    if settings.largest == DateUnit::Month {
        let months = round_date_scalar(total_months, settings.increment, settings.rounding_mode);
        return (0.0, months);
    }
    let years = (total_months / MONTHS_PER_YEAR as f64).trunc();
    let months = round_date_scalar(
        total_months - years * MONTHS_PER_YEAR as f64,
        settings.increment,
        settings.rounding_mode,
    );
    if months.abs() >= MONTHS_PER_YEAR as f64 {
        (
            years + months.signum(),
            months - months.signum() * MONTHS_PER_YEAR as f64,
        )
    } else {
        (years, months)
    }
}

fn to_iso_date((year, month, day, _): (i32, u32, u32, String)) -> IsoDate {
    IsoDate { year, month, day }
}

fn iso_date_difference(
    start: IsoDate,
    end: IsoDate,
    largest: DateUnit,
) -> Option<[f64; DURATION_RECORD_FIELDS]> {
    let difference =
        temporal_date::days_from_iso_date(end) - temporal_date::days_from_iso_date(start);
    let sign = difference.signum();
    let mut cursor = start;
    let mut fields = [0.0; DURATION_RECORD_FIELDS];
    if sign == 0 {
        return Some(fields);
    }
    if matches!(largest, DateUnit::Year) {
        let years = i128::from(end.year - start.year);
        let (count, next) = fit_largest(cursor, end, years, MONTHS_PER_YEAR)?;
        fields[DURATION_YEARS_FIELD] = count as f64;
        cursor = next;
    }
    if largest.counts_months() {
        let months = i128::from(end.year - cursor.year) * MONTHS_PER_YEAR
            + i128::from(end.month as i32 - cursor.month as i32);
        let (count, next) = fit_largest(cursor, end, months, 1)?;
        fields[DURATION_MONTHS_FIELD] = count as f64;
        cursor = next;
    }
    let remaining_days =
        temporal_date::days_from_iso_date(end) - temporal_date::days_from_iso_date(cursor);
    if matches!(largest, DateUnit::Week) {
        let weeks = remaining_days / DAYS_PER_WEEK;
        fields[DURATION_WEEKS_FIELD] = weeks as f64;
        cursor = temporal_date::shift_iso_days(cursor, weeks * DAYS_PER_WEEK)?;
    }
    fields[DURATION_DAYS_FIELD] =
        (temporal_date::days_from_iso_date(end) - temporal_date::days_from_iso_date(cursor)) as f64;
    Some(fields)
}

fn fit_largest(
    start: IsoDate,
    end: IsoDate,
    estimate: i128,
    month_scale: i128,
) -> Option<(i128, IsoDate)> {
    let direction = (temporal_date::days_from_iso_date(end)
        - temporal_date::days_from_iso_date(start))
    .signum();
    let mut count = estimate;
    let mut candidate = temporal_date::shift_iso_months(start, count * month_scale)?;
    if candidate.day != start.day || !reached_target(candidate, end, direction) {
        count -= i128::from(direction);
        candidate = temporal_date::shift_iso_months(start, count * month_scale)?;
    }
    let next_count = count + i128::from(direction);
    if let Some(next) = temporal_date::shift_iso_months(start, next_count * month_scale)
        .filter(|next| next.day == start.day && reached_target(*next, end, direction))
    {
        count = next_count;
        candidate = next;
    }
    Some((count, candidate))
}

fn reached_target(candidate: IsoDate, target: IsoDate, direction: i64) -> bool {
    if direction > 0 {
        (candidate.year, candidate.month, candidate.day) <= (target.year, target.month, target.day)
    } else {
        (candidate.year, candidate.month, candidate.day) >= (target.year, target.month, target.day)
    }
}
