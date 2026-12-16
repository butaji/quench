//! The year-month operations the public methods share: equality, `with`, the day reader, the
//! plain-date conversion, the span arithmetic and the difference, and the constructor from fields.
use super::*;

/// The day a PlainDate-like argument supplies.
const DAY_FIELDS: BagSpec = &[(BagField::Day, BagConversion::Integer)];

#[quench_macros::ext(TemporalPlainYearMonthHelpersVm)]
impl Vm {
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
        let fields = self.read_fields(p, item, CalendarId::Iso8601, DAY_FIELDS)?;
        let day = fields
            .int(BagField::Day)
            .ok_or_else(|| self.type_error(p, "Missing day".into()))?;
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
        let prototype = self.temporal_prototype(p, TemporalPrototype::PlainDate)?;
        Ok(self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(prototype)),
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
        let prototype = self.temporal_prototype(p, TemporalPrototype::PlainYearMonth)?;
        Ok(self.allocate_cell(Cell::TemporalPlainYearMonth {
            object: Box::new(Self::empty_object(prototype)),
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
