use super::*;
use crate::intl_datetime_parts::{DateTimeFields, TemporalKind};
use quench_intl::CalendarId;
use quench_runtime::units::NANOSECONDS_PER_MILLISECOND;

/// The year a Temporal value without one is formatted in.
const TEMPORAL_REFERENCE_YEAR: i32 = 1970;

/// The fields of a Temporal calendar date or date-time, or `None` for another cell.
pub(crate) fn temporal_date_time_fields(cell: Option<&Cell>) -> Option<DateTimeFields> {
    let cell = cell?;
    let mut fields = reference_date_fields();
    match cell {
        Cell::TemporalPlainDate { .. }
        | Cell::TemporalPlainMonthDay { .. }
        | Cell::TemporalPlainYearMonth { .. } => set_calendar_date_fields(&mut fields, cell),
        Cell::TemporalPlainDateTime { .. } => set_date_time_fields(&mut fields, cell),
        _ => return None,
    }
    fields.weekday = crate::temporal_date::iso_day_of_week(crate::temporal_date::IsoDate {
        year: fields.year,
        month: fields.month,
        day: fields.day,
    });
    Some(fields)
}

fn reference_date_fields() -> DateTimeFields {
    DateTimeFields {
        year: TEMPORAL_REFERENCE_YEAR,
        month: 1,
        day: 1,
        month_code: None,
        hour: 0,
        minute: 0,
        second: 0,
        millisecond: 0,
        weekday: 0,
        has_date: true,
        has_time: false,
        is_temporal: true,
        temporal_kind: None,
        calendar: None,
        related_year: None,
        cyclic_year: None,
        era: None,
        era_year: None,
    }
}

fn set_calendar_date_fields(fields: &mut DateTimeFields, cell: &Cell) {
    match cell {
        Cell::TemporalPlainDate {
            year,
            month,
            day,
            calendar,
            ..
        } => set_calendar_fields(
            fields,
            *year,
            *month,
            *day,
            Some(*calendar),
            TemporalKind::PlainDate,
        ),
        Cell::TemporalPlainMonthDay {
            month,
            day,
            reference_iso_year,
            calendar,
            ..
        } => set_calendar_fields(
            fields,
            *reference_iso_year,
            *month,
            *day,
            Some(*calendar),
            TemporalKind::PlainMonthDay,
        ),
        _ => set_year_month_calendar_fields(fields, cell),
    }
}

/// The fields of a Temporal year-month cell; other cells carry none.
fn set_year_month_calendar_fields(fields: &mut DateTimeFields, cell: &Cell) {
    if let Cell::TemporalPlainYearMonth {
        year,
        month,
        reference_iso_day,
        calendar,
        ..
    } = cell
    {
        set_calendar_fields(
            fields,
            *year,
            *month,
            *reference_iso_day,
            Some(*calendar),
            TemporalKind::PlainYearMonth,
        )
    }
}

fn set_calendar_fields(
    fields: &mut DateTimeFields,
    year: i32,
    month: u32,
    day: u32,
    calendar: Option<CalendarId>,
    kind: TemporalKind,
) {
    fields.year = year;
    fields.month = month;
    fields.day = day;
    fields.temporal_kind = Some(kind);
    fields.calendar = calendar;
}

fn set_date_time_fields(fields: &mut DateTimeFields, cell: &Cell) {
    if let Cell::TemporalPlainDateTime {
        date_time,
        calendar,
        ..
    } = cell
    {
        let quench_runtime::library_surface::IsoDateTimeFields { date, time } = **date_time;
        (fields.year, fields.month, fields.day) = date;
        let [hour, minute, second, millisecond, ..] = time;
        (
            fields.hour,
            fields.minute,
            fields.second,
            fields.millisecond,
        ) = (hour, minute, second, millisecond);
        fields.has_time = true;
        fields.temporal_kind = Some(TemporalKind::PlainDateTime);
        fields.calendar = Some(*calendar);
    }
}

#[quench_macros::ext(IntlDatetimeFieldsVm)]
impl Vm {
    fn date_time_fields_for_value(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        value: Value,
    ) -> Result<DateTimeFields, JsError> {
        let fields = temporal_date_time_fields(self.heap_reads().get(value))
            .or_else(|| self.temporal_plain_time_fields(value));
        match fields {
            Some(fields) => self.temporal_fields_for_formatter(p, formatter, fields),
            None => self.instant_fields_for_formatter(p, formatter, value),
        }
    }

    /// The fields of a Temporal value, checked against the formatter's styles and calendar.
    fn temporal_fields_for_formatter(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        mut fields: DateTimeFields,
    ) -> Result<DateTimeFields, JsError> {
        let resolved = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        let date_style = self.has_option(resolved, "dateStyle");
        let time_style = self.has_option(resolved, "timeStyle");
        let incompatible_style = (date_style || time_style)
            && !(fields.has_date && date_style || fields.has_time && time_style);
        if incompatible_style {
            return Err(self.type_error(
                p,
                "dateStyle/timeStyle is incompatible with this Temporal value".into(),
            ));
        }
        self.validate_temporal_options(p, formatter, &fields)?;
        fields.has_date = fields.has_date
            && self
                .date_time_slot(formatter, HiddenSlot::DateTimeFormatDate)
                .is_some_and(|value| value == Value::TRUE);
        fields.has_time =
            fields.has_time && self.temporal_formatter_has_time(formatter, resolved, &fields);
        self.calendarize_date_time_fields(formatter, &mut fields);
        Ok(fields)
    }

    fn temporal_formatter_has_time(
        &self,
        formatter: Value,
        resolved: Value,
        fields: &DateTimeFields,
    ) -> bool {
        self.date_time_slot(formatter, HiddenSlot::DateTimeFormatTime)
            .is_some_and(|value| value == Value::TRUE)
            || self
                .date_time_option(resolved, HiddenSlot::DateTimeFormatTemporalDefaults)
                .is_some_and(|value| value == Value::TRUE)
                && matches!(
                    fields.temporal_kind,
                    Some(TemporalKind::PlainDateTime | TemporalKind::PlainTime)
                )
            || fields.temporal_kind == Some(TemporalKind::PlainTime)
    }

    /// The fields of an epoch-based value: a Date, an Instant or a number of milliseconds.
    fn instant_fields_for_formatter(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        value: Value,
    ) -> Result<DateTimeFields, JsError> {
        if matches!(
            self.heap_reads().get(value),
            Some(Cell::TemporalZonedDateTime { .. })
        ) {
            return Err(self.type_error(p, "Temporal.ZonedDateTime is not supported".into()));
        }
        let milliseconds = self.epoch_milliseconds_for_value(p, value)?;
        let resolved = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        let zone = self
            .date_time_option(resolved, "timeZone")
            .and_then(|value| self.string_value(value));
        let date = date_in_time_zone(milliseconds, zone.as_deref())
            .map(|date| DateTimeFields::from_date(&date))
            .or_else(|| date_time_fields_at_time_clip(milliseconds, zone.as_deref()));
        let Some(mut fields) = date else {
            return Err(self.range_error(p, "Invalid time value".into()));
        };
        if matches!(
            self.heap_reads().get(value),
            Some(Cell::TemporalInstant { .. })
        ) {
            fields.temporal_kind = Some(TemporalKind::Instant);
        }
        self.set_instant_flags(formatter, resolved, &mut fields);
        self.calendarize_date_time_fields(formatter, &mut fields);
        Ok(fields)
    }

    /// The date and time flags an epoch-based value takes from its formatter.
    fn set_instant_flags(&self, formatter: Value, resolved: Value, fields: &mut DateTimeFields) {
        fields.has_date = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatDate)
            .is_some_and(|value| value == Value::TRUE);
        fields.has_time = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatTime)
            .is_some_and(|value| value == Value::TRUE)
            || fields.temporal_kind == Some(TemporalKind::Instant)
                && self
                    .date_time_option(resolved, HiddenSlot::DateTimeFormatTemporalDefaults)
                    .is_some_and(|value| value == Value::TRUE);
    }

    /// The milliseconds since the epoch a formattable value stands for, checked against the
    /// time clip.
    fn epoch_milliseconds_for_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<f64, JsError> {
        let milliseconds = if value.is_undefined() {
            HostContext::new(&mut *self.host)
                .invoke(CapabilityId::ClockMillis, None)
                .trunc()
        } else {
            match self.heap_reads().get(value) {
                Some(Cell::Date { milliseconds, .. }) => *milliseconds,
                Some(Cell::TemporalInstant {
                    epoch_nanoseconds, ..
                }) => (**epoch_nanoseconds as f64) / NANOSECONDS_PER_MILLISECOND as f64,
                _ => self.to_number(p, value)?,
            }
        };
        if !milliseconds.is_finite()
            || milliseconds.abs() > quench_runtime::vm::date::DATE_TIME_CLIP_LIMIT_MS
        {
            return Err(self.range_error(p, "Invalid time value".into()));
        }
        Ok(milliseconds)
    }

    fn calendarize_date_time_fields(&self, formatter: Value, fields: &mut DateTimeFields) {
        if !fields.has_date {
            return;
        }
        let resolved = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        let calendar = self
            .date_time_option(resolved, "calendar")
            .and_then(|value| self.string_value(value))
            .and_then(|name| quench_intl::calendar_id(&name))
            .unwrap_or(CalendarId::Gregory);
        let Some(date) =
            quench_intl::calendar_fields_from_iso(fields.year, fields.month, fields.day, calendar)
        else {
            return;
        };
        fields.year = date.year;
        fields.month = date.month;
        fields.day = date.day;
        fields.calendar = Some(calendar);
        fields.month_code = Some(date.month_code);
        fields.related_year = date.related_year;
        fields.cyclic_year = date.cyclic_year;
        fields.era = date.era;
        fields.era_year = date.era_year;
    }

    /// Checks a Temporal value's components and calendar against the formatter's options.
    fn validate_temporal_options(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        fields: &DateTimeFields,
    ) -> Result<(), JsError> {
        let resolved = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        self.check_month_day_and_year_month(p, resolved, fields)?;
        self.check_plain_date_and_time(p, resolved, fields)?;
        self.check_temporal_calendar(p, resolved, fields)
    }

    fn check_month_day_and_year_month(
        &mut self,
        p: &ResidualProgram,
        resolved: Value,
        fields: &DateTimeFields,
    ) -> Result<(), JsError> {
        if fields.temporal_kind == Some(TemporalKind::PlainMonthDay)
            && self.has_option(resolved, "year")
            && !self.has_option(resolved, "month")
            && !self.has_option(resolved, "day")
            && !self.has_option(resolved, "dateStyle")
        {
            return Err(
                self.type_error(p, "year is incompatible with Temporal.PlainMonthDay".into())
            );
        }
        if fields.temporal_kind == Some(TemporalKind::PlainYearMonth)
            && self.has_option(resolved, "day")
            && !self.has_option(resolved, "year")
            && !self.has_option(resolved, "month")
        {
            return Err(
                self.type_error(p, "day is incompatible with Temporal.PlainYearMonth".into())
            );
        }
        Ok(())
    }

    fn check_plain_date_and_time(
        &mut self,
        p: &ResidualProgram,
        resolved: Value,
        fields: &DateTimeFields,
    ) -> Result<(), JsError> {
        let has_time = ["dayPeriod", "hour", "minute", "second"]
            .into_iter()
            .any(|name| self.has_option(resolved, name));
        let has_date = ["weekday", "era", "year", "month", "day"]
            .into_iter()
            .any(|name| self.has_option(resolved, name));
        let has_date_style = self.has_option(resolved, "dateStyle");
        if matches!(
            fields.temporal_kind,
            Some(
                TemporalKind::PlainDate
                    | TemporalKind::PlainMonthDay
                    | TemporalKind::PlainYearMonth
            )
        ) && has_time
            && !has_date
            && !has_date_style
        {
            return Err(self.type_error(
                p,
                "time fields are incompatible with this Temporal value".into(),
            ));
        }
        self.check_plain_time_fields(p, resolved, fields)
    }

    /// A Temporal.PlainTime takes no date fields unless the defaults or an era name them.
    fn check_plain_time_fields(
        &mut self,
        p: &ResidualProgram,
        resolved: Value,
        fields: &DateTimeFields,
    ) -> Result<(), JsError> {
        let temporal_defaults = self
            .date_time_option(resolved, HiddenSlot::DateTimeFormatTemporalDefaults)
            .is_some_and(|value| value == Value::TRUE);
        let has_plain_time_only_date_field = ["year", "month", "day", "weekday"]
            .into_iter()
            .any(|name| self.has_option(resolved, name));
        let has_plain_time_field = ["hour", "minute", "second", "dayPeriod", "timeStyle"]
            .into_iter()
            .any(|name| self.has_option(resolved, name));
        if fields.temporal_kind == Some(TemporalKind::PlainTime)
            && !temporal_defaults
            && has_plain_time_only_date_field
            && !has_plain_time_field
            && !self.has_option(resolved, "era")
        {
            return Err(self.type_error(
                p,
                "date fields are incompatible with Temporal.PlainTime".into(),
            ));
        }
        Ok(())
    }

    fn check_temporal_calendar(
        &mut self,
        p: &ResidualProgram,
        resolved: Value,
        fields: &DateTimeFields,
    ) -> Result<(), JsError> {
        let Some(calendar) = fields.calendar else {
            return Ok(());
        };
        let format_calendar = self
            .date_time_option(resolved, "calendar")
            .and_then(|value| self.string_value(value))
            .and_then(|name| quench_intl::calendar_id(&name))
            .unwrap_or(CalendarId::Gregory);
        let compatible = if matches!(
            fields.temporal_kind,
            Some(TemporalKind::PlainMonthDay | TemporalKind::PlainYearMonth)
        ) {
            calendar == format_calendar
        } else {
            calendar.is_gregorian() || calendar == format_calendar
        };
        if !compatible {
            return Err(self.range_error(
                p,
                "Temporal calendar does not match formatter calendar".into(),
            ));
        }
        Ok(())
    }

    fn temporal_plain_time_fields(&self, value: Value) -> Option<DateTimeFields> {
        let object = self.object_data(value)?;
        let mut prototype = object.proto();
        let mut branded = false;
        while !prototype.is_null() {
            if self.is_temporal_prototype(prototype, TemporalPrototype::PlainTime) {
                branded = true;
                break;
            }
            prototype = self.object_data(prototype)?.proto();
        }
        if !branded {
            return None;
        }
        let field = |name: &str| {
            self.lookup_atom(name)
                .and_then(|atom| self.own_property(value, atom))
                .and_then(Value::as_number)
                .map(|number| number as u32)
                .unwrap_or_default()
        };
        let mut fields = DateTimeFields::from_components(
            TEMPORAL_REFERENCE_YEAR,
            1,
            1,
            field("hour"),
            field("minute"),
            field("second"),
            field("millisecond"),
        );
        fields.has_date = false;
        fields.is_temporal = true;
        fields.temporal_kind = Some(TemporalKind::PlainTime);
        Some(fields)
    }
}
