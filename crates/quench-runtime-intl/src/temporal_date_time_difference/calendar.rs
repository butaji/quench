use super::*;

/// The two ends of a calendar difference in order, and the receiver the difference is taken from.
#[derive(Clone, Copy)]
struct Span {
    start: DateTime,
    end: DateTime,
    receiver: DateTime,
    target: DateTime,
    receiver_is_end: bool,
}

impl Span {
    fn new(left: DateTime, right: DateTime, receiver_is_end: bool) -> Self {
        let (start, end) = if datetime_nanos(left.0, left.1) <= datetime_nanos(right.0, right.1) {
            (left, right)
        } else {
            (right, left)
        };
        let (receiver, target) = if receiver_is_end {
            (end, start)
        } else {
            (start, end)
        };
        Self {
            start,
            end,
            receiver,
            target,
            receiver_is_end,
        }
    }

    /// The receiver's time of day less the target's, in the difference's direction.
    fn time_gap(self) -> i128 {
        if self.receiver_is_end {
            time_nanos(self.receiver.1) - time_nanos(self.target.1)
        } else {
            time_nanos(self.target.1) - time_nanos(self.receiver.1)
        }
    }

    /// The step from the receiver toward the other end, in months: -1 or 1 times a unit.
    fn receiver_unit_direction(self) -> i128 {
        if self.receiver_is_end {
            -MONTHS_PER_YEAR.signum()
        } else {
            MONTHS_PER_YEAR.signum()
        }
    }
}

/// The calendar fields of a difference as they are being balanced.
#[derive(Clone, Copy, Default)]
struct CalendarParts {
    years: i128,
    months: i128,
    weeks: i128,
    days: i64,
    time: i128,
}

#[quench_macros::ext(TemporalDateTimeCalendarVm)]
impl Vm {
    pub(super) fn balance_calendar_difference(
        &mut self,
        p: &ResidualProgram,
        left: DateTime,
        right: DateTime,
        sign: i128,
        receiver_is_end: bool,
        options: &DifferenceOptions,
        fields: &mut [f64; DURATION_RECORD_FIELDS],
    ) -> Result<(), JsError> {
        let span = Span::new(left, right, receiver_is_end);
        let mut parts = borrow_day_for_negative_time(CalendarParts {
            days: temporal_date::days_from_iso_date(span.end.0)
                - temporal_date::days_from_iso_date(span.start.0),
            time: span.time_gap(),
            ..CalendarParts::default()
        });
        if matches!(options.largest, "year" | "month") {
            parts = self.split_year_month(p, span, options.largest, parts)?;
        }
        if options.largest == "week" {
            let days_per_week = i64::try_from(DAYS_PER_WEEK).expect("days per week fits i64");
            parts.weeks = i128::from(parts.days / days_per_week);
            parts.days %= days_per_week;
        }
        if let Some((value, unit_nanos)) =
            self.rounded_calendar_unit(p, span, parts, options.smallest)?
        {
            parts = self.apply_rounded_calendar_unit(p, options, sign, value, unit_nanos)?;
        }
        if options.largest == "year"
            && !matches!(options.smallest, "year" | "month" | "week" | "day")
        {
            parts = self.carry_year_residual(p, span, options, sign, parts)?;
        }
        parts = self.round_day_or_time(p, options, sign, parts)?;
        write_calendar_fields(parts, sign, fields);
        Ok(())
    }

    /// Splits the span into whole months, and years when `largest` is a year, leaving the
    /// days and time that remain.
    fn split_year_month(
        &mut self,
        p: &ResidualProgram,
        span: Span,
        largest: &str,
        parts: CalendarParts,
    ) -> Result<CalendarParts, JsError> {
        let mut months = i128::from(span.end.0.year - span.start.0.year) * MONTHS_PER_YEAR
            + i128::from(span.end.0.month as i32 - span.start.0.month as i32);
        let receiver_anchor = receiver_shift(span, months);
        let anchor_from_receiver = receiver_anchor.is_some();
        let anchor = receiver_anchor
            .or_else(|| shift_months_clamped(span.start.0, months))
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        if overshoots_month(span, anchor, anchor_from_receiver) {
            months -= 1;
        }
        let anchor = if anchor_from_receiver {
            receiver_shift(span, months)
        } else {
            shift_months_clamped(span.start.0, months)
        }
        .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        let days = days_from_anchor_to_target(span, anchor);
        let mut parts = borrow_day_for_negative_time(CalendarParts {
            days,
            months,
            time: span.time_gap(),
            ..parts
        });
        if largest == "year" {
            parts.years = parts.months.div_euclid(MONTHS_PER_YEAR);
            parts.months = parts.months.rem_euclid(MONTHS_PER_YEAR);
        }
        Ok(parts)
    }

    /// The nanoseconds in one unit of `unit_months` months, counted `count` units from the
    /// receiver, and the target's distance past the start of that unit.
    fn calendar_unit_nanos(
        &mut self,
        p: &ResidualProgram,
        span: Span,
        unit_months: i128,
        count: i128,
    ) -> Result<(i128, i128), JsError> {
        let direction = span.receiver_unit_direction();
        let anchor = shift_months_clamped(span.receiver.0, direction * unit_months * count)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        let boundary = shift_months_clamped(anchor, direction * unit_months)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        let unit_nanos = datetime_nanos(boundary, span.receiver.1)
            .abs_diff(datetime_nanos(anchor, span.receiver.1))
            .try_into()
            .unwrap_or(i128::MAX);
        let remainder = datetime_nanos(span.target.0, span.target.1)
            .abs_diff(datetime_nanos(anchor, span.receiver.1))
            .try_into()
            .unwrap_or(i128::MAX);
        Ok((unit_nanos, remainder))
    }

    /// The smallest unit's nanoseconds and the value that rounds on it, when it is a
    /// calendar unit.
    fn rounded_calendar_unit(
        &mut self,
        p: &ResidualProgram,
        span: Span,
        parts: CalendarParts,
        smallest: &str,
    ) -> Result<Option<(i128, i128)>, JsError> {
        match smallest {
            "year" => {
                let (year_nanos, remainder) =
                    self.calendar_unit_nanos(p, span, MONTHS_PER_YEAR, parts.years)?;
                Ok(Some((parts.years * year_nanos + remainder, year_nanos)))
            }
            "month" => {
                let total_months = parts.years * MONTHS_PER_YEAR + parts.months;
                let (month_nanos, remainder) =
                    self.calendar_unit_nanos(p, span, 1, total_months)?;
                Ok(Some((total_months * month_nanos + remainder, month_nanos)))
            }
            "week" => Ok(week_unit_nanos(span, parts)),
            _ => Ok(None),
        }
    }

    /// The rounded calendar amount, placed in the field of the smallest unit alone.
    fn apply_rounded_calendar_unit(
        &mut self,
        p: &ResidualProgram,
        options: &DifferenceOptions,
        sign: i128,
        value: i128,
        unit_nanos: i128,
    ) -> Result<CalendarParts, JsError> {
        let rounded = quench_temporal::round_temporal_nanoseconds(
            value * sign,
            unit_nanos * options.increment,
            &options.rounding_mode,
        )
        .abs()
            * options.increment;
        let mut parts = CalendarParts::default();
        match options.smallest {
            "year" => parts.years = rounded,
            "month" if options.largest == "month" => parts.months = rounded,
            "month" => {
                parts.years = rounded.div_euclid(MONTHS_PER_YEAR);
                parts.months = rounded.rem_euclid(MONTHS_PER_YEAR);
            }
            "week" if options.largest == "week" => parts.weeks = rounded,
            "week" => {
                parts.days = i64::try_from(rounded * DAYS_PER_WEEK)
                    .map_err(|_| self.range_error(p, "Invalid PlainDateTime".into()))?;
            }
            _ => {}
        }
        Ok(parts)
    }

    /// Counts one more year when the days left over reach a whole year at the smallest unit.
    fn carry_year_residual(
        &mut self,
        p: &ResidualProgram,
        span: Span,
        options: &DifferenceOptions,
        sign: i128,
        parts: CalendarParts,
    ) -> Result<CalendarParts, JsError> {
        let subday = time_nanos(span.end.1) - time_nanos(span.start.1);
        let anchor = shift_months_clamped(span.start.0, parts.years * MONTHS_PER_YEAR)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        let year_days = i128::from(temporal_date::iso_days_in_year(anchor.year));
        let residual_days = temporal_date::days_from_iso_date(span.end.0)
            - temporal_date::days_from_iso_date(anchor);
        let residual = i128::from(residual_days) * NANOS_PER_DAY + subday;
        let quantum = unit_nanos(options.smallest) * options.increment;
        let rounded_residual = quench_temporal::round_temporal_nanoseconds(
            residual * sign,
            quantum,
            &options.rounding_mode,
        )
        .abs()
            * quantum;
        if rounded_residual >= year_days * NANOS_PER_DAY {
            return Ok(CalendarParts {
                years: parts.years + 1,
                ..CalendarParts::default()
            });
        }
        Ok(parts)
    }

    /// Rounds the days (for a day smallest unit) or the time of day to the increment.
    fn round_day_or_time(
        &mut self,
        p: &ResidualProgram,
        options: &DifferenceOptions,
        sign: i128,
        mut parts: CalendarParts,
    ) -> Result<CalendarParts, JsError> {
        if options.smallest == "day" {
            let day = NANOS_PER_DAY;
            let quantity = parts.days as f64 + parts.time as f64 / day as f64;
            let rounded = quench_temporal::round_temporal_nanoseconds(
                (quantity * day as f64) as i128 * sign,
                day * options.increment,
                &options.rounding_mode,
            )
            .abs();
            parts.days = i64::try_from(rounded * options.increment)
                .map_err(|_| self.range_error(p, "Invalid PlainDateTime".into()))?;
            parts.time = 0;
        } else {
            let quantum = unit_nanos(options.smallest) * options.increment;
            parts.time = quench_temporal::round_temporal_nanoseconds(
                parts.time * sign,
                quantum,
                &options.rounding_mode,
            ) * quantum;
            parts.time = parts.time.abs();
            if parts.time >= NANOS_PER_DAY {
                parts.days += 1;
                parts.time -= NANOS_PER_DAY;
            }
        }
        Ok(parts)
    }
}

/// The nanoseconds of a week, counted from the days and time left, and the nanoseconds of
/// one week; `None` when nothing is left to count.
fn week_unit_nanos(span: Span, parts: CalendarParts) -> Option<(i128, i128)> {
    if parts.days == 0 && parts.time == 0 {
        return None;
    }
    let subday = time_nanos(span.end.1) - time_nanos(span.start.1);
    Some((
        (parts.weeks * DAYS_PER_WEEK + i128::from(parts.days)) * NANOS_PER_DAY + subday,
        DAYS_PER_WEEK * NANOS_PER_DAY,
    ))
}

/// Whether the month count overshoots the target, so one month fewer is taken.
fn overshoots_month(span: Span, anchor: IsoDate, anchor_from_receiver: bool) -> bool {
    let anchor_calendar = (
        anchor.year,
        anchor.month,
        span.receiver.0.day,
        time_nanos(span.receiver.1),
    );
    let target_calendar = (
        span.target.0.year,
        span.target.0.month,
        span.target.0.day,
        time_nanos(span.target.1),
    );
    (anchor_from_receiver && span.receiver_is_end && anchor_calendar < target_calendar)
        || (anchor_from_receiver && !span.receiver_is_end && anchor_calendar > target_calendar)
        || (!anchor_from_receiver
            && datetime_nanos(anchor, span.start.1) > datetime_nanos(span.end.0, span.end.1))
}

/// The receiver's date `months` away from it, toward the other end.
fn receiver_shift(span: Span, months: i128) -> Option<IsoDate> {
    shift_months_clamped(
        span.receiver.0,
        if span.receiver_is_end {
            -months
        } else {
            months
        },
    )
}

/// Borrows a day for a negative time of day, so the time is never negative.
fn borrow_day_for_negative_time(mut parts: CalendarParts) -> CalendarParts {
    if parts.time < 0 {
        parts.days -= 1;
        parts.time += NANOS_PER_DAY;
    }
    parts
}

fn write_calendar_fields(
    parts: CalendarParts,
    sign: i128,
    fields: &mut [f64; DURATION_RECORD_FIELDS],
) {
    fields[DURATION_YEARS_FIELD] = (parts.years * sign) as f64;
    fields[DURATION_MONTHS_FIELD] = (parts.months * sign) as f64;
    fields[DURATION_WEEKS_FIELD] = (parts.weeks * sign) as f64;
    fields[DURATION_DAYS_FIELD] = (i128::from(parts.days) * sign) as f64;
    let mut remainder = parts.time;
    for (index, scale) in TIME_UNIT_NANOSECOND_SCALES.into_iter().enumerate() {
        fields[DURATION_HOURS_FIELD + index] = (remainder / scale * sign) as f64;
        remainder %= scale;
    }
}

/// The days from the anchor to the target, counted toward the receiver's side.
fn days_from_anchor_to_target(span: Span, anchor: IsoDate) -> i64 {
    if span.receiver_is_end {
        temporal_date::days_from_iso_date(anchor) - temporal_date::days_from_iso_date(span.target.0)
    } else {
        temporal_date::days_from_iso_date(span.target.0) - temporal_date::days_from_iso_date(anchor)
    }
}
