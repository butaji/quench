use super::*;
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;

pub(super) mod from;
use from::TemporalPlainYearMonthFromVm;
mod with;
use quench_temporal::{Arithmetic, DifferenceDirection, Overflow};
use with::TemporalPlainYearMonthWithVm;

/// The index of a duration record's first field below months: its weeks.
const DURATION_WEEK_FIELD: usize = 2;

#[quench_macros::ext(TemporalPlainYearMonthVm)]
impl Vm {
    pub(super) fn temporal_plain_year_month_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let year = self.plain_date_integer(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let month = self.plain_date_integer(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let calendar = self.calendar_argument(
            p,
            args.get(CALENDAR_ARG_INDEX)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        let reference_value = args
            .get(REFERENCE_DAY_ARG_INDEX)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        let reference = if reference_value.is_undefined() {
            DEFAULT_REFERENCE_ISO_DAY
        } else {
            self.plain_date_integer(p, reference_value)? as u32
        };
        self.validate_plain_year_month_range(p, year, month, reference)?;
        let prototype =
            self.constructor_prototype(p, new_target, self.proto.temporal_plain_year_month)?;
        Ok(self.allocate_cell(Cell::TemporalPlainYearMonth {
            object: Box::new(Self::empty_object(prototype)),
            year,
            month: month as u32,
            calendar,
            reference_iso_day: reference,
        }))
    }

    fn validate_plain_year_month_range(
        &mut self,
        p: &ResidualProgram,
        year: i32,
        month: i32,
        day: u32,
    ) -> Result<(), JsError> {
        let in_year_range = (crate::temporal_date::MIN_ISO_YEAR
            ..=crate::temporal_date::MAX_ISO_YEAR)
            .contains(&year);
        let in_month_range = (1..=crate::temporal_date::ISO_MONTHS_PER_YEAR).contains(&month);
        let in_year_month_range = (year, month)
            >= (crate::temporal_date::MIN_ISO_YEAR, MIN_SUPPORTED_ISO_MONTH)
            && (year, month) <= (crate::temporal_date::MAX_ISO_YEAR, MAX_SUPPORTED_ISO_MONTH);
        let valid_reference_day =
            iso_days_in_month(year, month).is_some_and(|days| (1..=days as u32).contains(&day));
        if !in_year_range || !in_month_range || !in_year_month_range || !valid_reference_day {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        Ok(())
    }

    pub(super) fn plain_year_month_from(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(Native::TemporalPlainYearMonth);
        self.temporal_plain_year_month_from(p, constructor, args)
    }

    pub(super) fn plain_year_month_calendar_id(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (_, _, calendar, _) = self.plain_year_month_receiver(p, this)?;
        Ok(self.allocate_string(calendar.name().into()))
    }

    pub(super) fn plain_year_month_year(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(Value::number(f64::from(
            fields.as_ref().map_or(year, |fields| fields.year),
        )))
    }

    pub(super) fn plain_year_month_month(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(Value::number(f64::from(
            fields.as_ref().map_or(month, |fields| fields.month),
        )))
    }

    pub(super) fn plain_year_month_month_code(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(self.allocate_string(
            fields
                .map_or_else(
                    || format!("M{month:0width$}", width = ISO_MONTH_CODE_DIGITS),
                    |fields| fields.month_code,
                )
                .into(),
        ))
    }

    pub(super) fn plain_year_month_era(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(fields
            .and_then(|fields| fields.era)
            .map_or(Value::UNDEFINED, |era| self.allocate_string(era.into())))
    }

    pub(super) fn plain_year_month_era_year(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(fields
            .and_then(|fields| fields.era_year)
            .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year))))
    }

    pub(super) fn plain_year_month_reference_iso_day(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (_, _, _, reference_day) = self.plain_year_month_receiver(p, this)?;
        Ok(Value::number(f64::from(reference_day)))
    }

    pub(super) fn plain_year_month_days_in_month(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(Value::number(f64::from(fields.as_ref().map_or_else(
            || iso_days_in_month(year, month as i32).unwrap_or(LONGEST_ISO_MONTH_DAYS) as u32,
            |fields| fields.days_in_month,
        ))))
    }

    pub(super) fn plain_year_month_days_in_year(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(Value::number(f64::from(
            fields
                .as_ref()
                .map_or_else(|| iso_days_in_year(year), |fields| fields.days_in_year),
        )))
    }

    pub(super) fn plain_year_month_months_in_year(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(Value::number(f64::from(fields.as_ref().map_or(
            crate::temporal_date::ISO_MONTHS_PER_YEAR as u32,
            |fields| fields.months_in_year,
        ))))
    }

    pub(super) fn plain_year_month_in_leap_year(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        Ok(
            if fields.map_or_else(|| iso_is_leap_year(year), |fields| fields.is_leap_year) {
                Value::TRUE
            } else {
                Value::FALSE
            },
        )
    }

    pub(super) fn plain_year_month_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.plain_year_month_receiver(p, this)?;
        self.year_month_equals(p, args, fields)
    }

    pub(super) fn plain_year_month_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        self.year_month_to_plain_date(p, args, (year, month, reference_day, calendar))
    }

    pub(super) fn plain_year_month_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        self.year_month_with(p, args, calendar_fields, (year, month), calendar)
    }

    pub(super) fn plain_year_month_value_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.plain_year_month_receiver(p, this)?;
        Err(self.type_error(p, "Cannot convert PlainYearMonth to a number".into()))
    }

    /// The `add` (or `subtract`) method of a PlainYearMonth.
    pub(super) fn plain_year_month_add(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        operation: Arithmetic,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        self.temporal_plain_year_month_add(
            p,
            operation,
            args,
            year,
            month,
            reference_day,
            calendar,
        )
    }

    /// The `until` (or `since`) method of a PlainYearMonth.
    pub(super) fn plain_year_month_difference(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        direction: DifferenceDirection,
    ) -> Result<Value, JsError> {
        let (year, month, calendar, reference_day) = self.plain_year_month_receiver(p, this)?;
        self.temporal_plain_year_month_difference_native(
            p,
            direction,
            args,
            year,
            month,
            reference_day,
            calendar,
        )
    }

    /// The receiver as a PlainYearMonth: its year, month, calendar and reference day.
    pub(super) fn plain_year_month_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(i32, u32, CalendarId, u32), JsError> {
        let Some(Cell::TemporalPlainYearMonth {
            year,
            month,
            calendar,
            reference_iso_day,
            ..
        }) = self.heap_reads().get(this)
        else {
            return Err(self.incompatible_calendar_receiver(p));
        };
        Ok((*year, *month, *calendar, *reference_iso_day))
    }

    /// Whether another PlainYearMonth names the same year, month, calendar and reference day.
    fn year_month_equals(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        (year, month, calendar, reference_day): (i32, u32, CalendarId, u32),
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(Native::TemporalPlainYearMonth);
        let other = self.temporal_plain_year_month_from(p, constructor, args)?;
        Ok(match self.heap_reads().get(other) {
            Some(Cell::TemporalPlainYearMonth {
                year: other_year,
                month: other_month,
                calendar: other_calendar,
                reference_iso_day: other_day,
                ..
            }) if *other_year == year
                && *other_month == month
                && *other_calendar == calendar
                && *other_day == reference_day =>
            {
                Value::TRUE
            }
            _ => Value::FALSE,
        })
    }

    /// A `with` on a PlainYearMonth, from the fields its calendar resolves its year and month to.
    fn year_month_with(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        calendar_fields: Option<quench_intl::CalendarDate>,
        (year, month): (i32, u32),
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        self.temporal_plain_year_month_with(
            p,
            args,
            calendar_fields.as_ref().map_or(year, |fields| fields.year),
            calendar_fields
                .as_ref()
                .map_or(month, |fields| fields.month),
            calendar_fields.as_ref().map_or_else(
                || format!("M{month:02}"),
                |fields| fields.month_code.clone(),
            ),
            calendar,
        )
    }

    /// The day an argument names, which must be present and positive.
    fn read_required_day(&mut self, p: &ResidualProgram, item: Value) -> Result<i32, JsError> {
        let day_atom = self.intern_atom("day");
        let day_value = self.get_property(p, item, day_atom)?;
        if day_value.is_undefined() {
            return Err(self.type_error(p, "Missing day".into()));
        }
        let day = self.plain_date_integer(p, day_value)?;
        if day < 1 {
            return Err(self.range_error(p, "Invalid PlainDate".into()));
        }
        Ok(day)
    }

    /// The PlainDate of a PlainYearMonth on the day its argument names.
    fn year_month_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        (year, month, reference_day, calendar): (i32, u32, u32, CalendarId),
    ) -> Result<Value, JsError> {
        let item = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(item) {
            return Err(self.type_error(p, "Invalid PlainDate fields".into()));
        }
        let day = self.read_required_day(p, item)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, calendar);
        let (calendar_year, calendar_month) =
            fields.map_or((year, month), |fields| (fields.year, fields.month));
        let iso = quench_intl::calendar_date_to_iso_with_overflow(
            calendar_year,
            calendar_month,
            day as u32,
            calendar,
            Overflow::Constrain,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        let date = checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        Ok(self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(self.proto.temporal_plain_date)),
            year: date.year,
            month: date.month,
            day: date.day,
            calendar,
        }))
    }

    /// The years and months a PlainYearMonth add or subtract moves by, and whether the day constrains.
    fn year_month_add_span(
        &mut self,
        p: &ResidualProgram,
        operation: Arithmetic,
        args: &[Value],
    ) -> Result<([f64; TEMPORAL_DURATION_FIELDS], Overflow), JsError> {
        let mut duration =
            self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        self.validate_duration_fields(p, &duration)?;
        let overflow =
            self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        if duration[DURATION_WEEK_FIELD..]
            .iter()
            .any(|field| *field != 0.0)
        {
            return Err(self.range_error(p, "Invalid duration".into()));
        }
        match operation {
            Arithmetic::Add => {}
            Arithmetic::Subtract => {
                duration[0] = -duration[0];
                duration[1] = -duration[1];
            }
        }
        Ok((duration, overflow))
    }

    fn temporal_plain_year_month_add(
        &mut self,
        p: &ResidualProgram,
        operation: Arithmetic,
        args: &[Value],
        year: i32,
        month: u32,
        reference_day: u32,
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let (duration, overflow) = self.year_month_add_span(p, operation, args)?;
        if checked_iso_date(year, month as i32, reference_day as i32).is_none() {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        let result = quench_intl::calendar_date_add(
            (year, month, reference_day),
            (duration[0] as i64, duration[1] as i64, 0, 0),
            calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth".into()))?;
        self.validate_plain_year_month_range(p, result.0, result.1 as i32, result.2)?;
        Ok(self.allocate_cell(Cell::TemporalPlainYearMonth {
            object: Box::new(Self::empty_object(self.proto.temporal_plain_year_month)),
            year: result.0,
            month: result.1,
            calendar,
            reference_iso_day: result.2,
        }))
    }

    fn temporal_plain_year_month_difference_native(
        &mut self,
        p: &ResidualProgram,
        direction: DifferenceDirection,
        args: &[Value],
        year: i32,
        month: u32,
        reference_day: u32,
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(Native::TemporalPlainYearMonth);
        let other_args = [args.first().copied().unwrap_or(Value::UNDEFINED)];
        let other = self.temporal_plain_year_month_from(p, constructor, &other_args)?;
        let (other_year, other_month, other_reference_day, other_calendar) =
            match self.heap_reads().get(other) {
                Some(Cell::TemporalPlainYearMonth {
                    year,
                    month,
                    calendar,
                    reference_iso_day,
                    ..
                }) => (*year, *month, *reference_iso_day, *calendar),
                _ => return Err(self.type_error(p, "Invalid PlainYearMonth".into())),
            };
        if calendar != other_calendar {
            return Err(self.range_error(p, "Calendars must match".into()));
        }
        self.temporal_plain_year_month_difference(
            p,
            direction,
            (year, month, reference_day),
            (other_year, other_month, other_reference_day),
            calendar,
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
        )
    }

    fn make_plain_year_month(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        year: i32,
        month: u32,
        calendar: CalendarId,
        day: u32,
    ) -> Result<Value, JsError> {
        let reference = if day == DEFAULT_REFERENCE_ISO_DAY {
            Value::UNDEFINED
        } else {
            Value::number(f64::from(day))
        };
        let args = [
            Value::number(f64::from(year)),
            Value::number(f64::from(month)),
            self.allocate_string(calendar.name().into()),
            reference,
        ];
        self.temporal_plain_year_month_construct(p, &args, constructor)
    }
}
