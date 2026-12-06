use super::*;
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;

pub(super) mod from;
use from::TemporalPlainYearMonthFromVm;
mod with;
use with::TemporalPlainYearMonthWithVm;

/// The index of a duration record's first field below months: its weeks.
const DURATION_WEEK_FIELD: usize = 2;

#[quench_macros::ext(TemporalPlainYearMonthVm)]
impl Vm {
    fn temporal_plain_year_month_construct(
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
        let prototype = self.constructor_prototype(
            p,
            new_target,
            self.prototypes.temporal_plain_year_month_proto,
        )?;
        Ok(self.allocate_cell(Cell::TemporalPlainYearMonth {
            object: Box::new(Self::empty_object(prototype)),
            year,
            month: month as u32,
            calendar: Box::new(calendar),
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

    fn temporal_plain_year_month_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        (year, month, calendar, reference_day): (i32, u32, String, u32),
    ) -> Result<Value, JsError> {
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(year, month, reference_day, &calendar);
        match native {
            Native::TemporalPlainYearMonthEquals => {
                self.year_month_equals(p, args, (year, month, calendar, reference_day))
            }
            Native::TemporalPlainYearMonthAdd
            | Native::TemporalPlainYearMonthSubtract
            | Native::TemporalPlainYearMonthUntil
            | Native::TemporalPlainYearMonthSince => {
                self.year_month_arithmetic(p, native, args, (year, month, reference_day, calendar))
            }
            Native::TemporalPlainYearMonthWith => {
                self.year_month_with(p, args, calendar_fields, (year, month), calendar)
            }
            Native::TemporalPlainYearMonthToPlainDate => {
                self.year_month_to_plain_date(p, args, (year, month, reference_day, calendar))
            }
            Native::TemporalPlainYearMonthValueOf => {
                Err(self.type_error(p, "Cannot convert PlainYearMonth to a number".into()))
            }
            _ => self.year_month_getter(
                p,
                native,
                calendar_fields,
                (year, month, reference_day),
                calendar,
            ),
        }
    }

    /// The calendar-id, field and era getters of a PlainYearMonth.
    fn year_month_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        calendar_fields: Option<quench_intl::CalendarDate>,
        (year, month, reference_day): (i32, u32, u32),
        calendar: String,
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainYearMonthCalendarIdGetter => {
                Ok(self.allocate_string(calendar.into()))
            }
            Native::TemporalPlainYearMonthYearGetter => Ok(Value::number(f64::from(
                calendar_fields.as_ref().map_or(year, |fields| fields.year),
            ))),
            Native::TemporalPlainYearMonthMonthGetter => Ok(Value::number(f64::from(
                calendar_fields
                    .as_ref()
                    .map_or(month, |fields| fields.month),
            ))),
            Native::TemporalPlainYearMonthMonthCodeGetter => Ok(self.allocate_string(
                calendar_fields
                    .map_or_else(
                        || format!("M{month:0width$}", width = ISO_MONTH_CODE_DIGITS),
                        |fields| fields.month_code,
                    )
                    .into(),
            )),
            Native::TemporalPlainYearMonthEraGetter => Ok(calendar_fields
                .and_then(|fields| fields.era)
                .map_or(Value::UNDEFINED, |era| self.allocate_string(era.into()))),
            Native::TemporalPlainYearMonthEraYearGetter => Ok(calendar_fields
                .and_then(|fields| fields.era_year)
                .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year)))),
            _ => {
                self.year_month_day_getter(p, native, calendar_fields, (year, month, reference_day))
            }
        }
    }

    /// The reference-day, day-count and leap-year getters of a PlainYearMonth.
    fn year_month_day_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        calendar_fields: Option<quench_intl::CalendarDate>,
        (year, month, reference_day): (i32, u32, u32),
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainYearMonthReferenceISODayGetter => {
                Ok(Value::number(f64::from(reference_day)))
            }
            Native::TemporalPlainYearMonthDaysInMonthGetter => Ok(Value::number(f64::from(
                calendar_fields.as_ref().map_or_else(
                    || {
                        iso_days_in_month(year, month as i32).unwrap_or(LONGEST_ISO_MONTH_DAYS)
                            as u32
                    },
                    |fields| fields.days_in_month,
                ),
            ))),
            Native::TemporalPlainYearMonthDaysInYearGetter => Ok(Value::number(f64::from(
                calendar_fields
                    .as_ref()
                    .map_or_else(|| iso_days_in_year(year), |fields| fields.days_in_year),
            ))),
            _ => self.year_month_calendar_getter(p, native, calendar_fields, year),
        }
    }

    /// The months-in-year and leap-year getters of a PlainYearMonth.
    fn year_month_calendar_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        calendar_fields: Option<quench_intl::CalendarDate>,
        year: i32,
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainYearMonthMonthsInYearGetter => {
                Ok(Value::number(f64::from(calendar_fields.as_ref().map_or(
                    crate::temporal_date::ISO_MONTHS_PER_YEAR as u32,
                    |fields| fields.months_in_year,
                ))))
            }
            Native::TemporalPlainYearMonthInLeapYearGetter => Ok(
                if calendar_fields
                    .map_or_else(|| iso_is_leap_year(year), |fields| fields.is_leap_year)
                {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            ),
            _ => Err(self.type_error(p, "Temporal.PlainYearMonth method not implemented".into())),
        }
    }

    /// Whether another PlainYearMonth names the same year, month, calendar and reference day.
    fn year_month_equals(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        (year, month, calendar, reference_day): (i32, u32, String, u32),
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
                && *other_calendar == Box::new(calendar)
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
        calendar: String,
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
        (year, month, reference_day, calendar): (i32, u32, u32, String),
    ) -> Result<Value, JsError> {
        let item = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(item) {
            return Err(self.type_error(p, "Invalid PlainDate fields".into()));
        }
        let day = self.read_required_day(p, item)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, reference_day, &calendar);
        let (calendar_year, calendar_month) =
            fields.map_or((year, month), |fields| (fields.year, fields.month));
        let iso = quench_intl::calendar_date_to_iso_with_overflow(
            calendar_year,
            calendar_month,
            day as u32,
            &calendar,
            true,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        let date = checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        Ok(self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(
                self.prototypes.temporal_plain_date_proto,
            )),
            year: date.year,
            month: date.month,
            day: date.day,
            calendar: Box::new(calendar),
        }))
    }

    /// The years and months a PlainYearMonth add or subtract moves by, and whether the day constrains.
    fn year_month_add_span(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<([f64; TEMPORAL_DURATION_FIELDS], bool), JsError> {
        let mut duration =
            self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        self.validate_duration_fields(p, &duration)?;
        let constrain =
            self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        if duration[DURATION_WEEK_FIELD..]
            .iter()
            .any(|field| *field != 0.0)
        {
            return Err(self.range_error(p, "Invalid duration".into()));
        }
        if native == Native::TemporalPlainYearMonthSubtract {
            duration[0] = -duration[0];
            duration[1] = -duration[1];
        }
        Ok((duration, constrain))
    }

    /// Dispatches the PlainYearMonth methods that move the value or measure it against another.
    fn year_month_arithmetic(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        (year, month, reference_day, calendar): (i32, u32, u32, String),
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainYearMonthAdd | Native::TemporalPlainYearMonthSubtract => self
                .temporal_plain_year_month_add(
                    p,
                    native,
                    args,
                    year,
                    month,
                    reference_day,
                    calendar,
                ),
            _ => self.temporal_plain_year_month_difference_native(
                p,
                native,
                args,
                year,
                month,
                reference_day,
                calendar,
            ),
        }
    }

    fn temporal_plain_year_month_add(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        year: i32,
        month: u32,
        reference_day: u32,
        calendar: String,
    ) -> Result<Value, JsError> {
        let (duration, constrain) = self.year_month_add_span(p, native, args)?;
        if checked_iso_date(year, month as i32, reference_day as i32).is_none() {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        let result = quench_intl::calendar_date_add(
            (year, month, reference_day),
            (duration[0] as i64, duration[1] as i64, 0, 0),
            &calendar,
            constrain,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth".into()))?;
        self.validate_plain_year_month_range(p, result.0, result.1 as i32, result.2)?;
        Ok(self.allocate_cell(Cell::TemporalPlainYearMonth {
            object: Box::new(Self::empty_object(
                self.prototypes.temporal_plain_year_month_proto,
            )),
            year: result.0,
            month: result.1,
            calendar: Box::new(calendar),
            reference_iso_day: result.2,
        }))
    }

    fn temporal_plain_year_month_difference_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        year: i32,
        month: u32,
        reference_day: u32,
        calendar: String,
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
                }) => (*year, *month, *reference_iso_day, calendar.to_string()),
                _ => return Err(self.type_error(p, "Invalid PlainYearMonth".into())),
            };
        if calendar != other_calendar {
            return Err(self.range_error(p, "Calendars must match".into()));
        }
        self.temporal_plain_year_month_difference(
            p,
            native,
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
        calendar: String,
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
            self.allocate_string(calendar.into()),
            reference,
        ];
        self.temporal_plain_year_month_construct(p, &args, constructor)
    }
}
