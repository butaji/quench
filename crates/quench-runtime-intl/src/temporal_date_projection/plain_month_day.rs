use super::*;

pub(super) mod bag;
mod with;
use bag::TemporalPlainMonthDayBagVm;
use quench_temporal::Overflow;
use with::TemporalPlainMonthDayWithVm;

/// The year fields a PlainMonthDay reads from a PlainDate-like argument, in the order the spec reads them.
const MONTH_DAY_YEAR_FIELDS: BagSpec = &[
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Year, BagConversion::Integer),
];

#[quench_macros::ext(TemporalPlainMonthDayVm)]
impl Vm {
    pub(super) fn temporal_plain_month_day_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let month =
            self.plain_date_integer(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let day = self.plain_date_integer(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let calendar = self.calendar_argument(
            p,
            args.get(CALENDAR_ARG_INDEX)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        let year = self.month_day_reference_year(p, args, month, day, calendar)?;
        let fallback = self.temporal_prototype(p, TemporalPrototype::PlainMonthDay)?;
        let prototype = self.constructor_prototype(p, new_target, fallback)?;
        Ok(self.allocate_cell(Cell::TemporalPlainMonthDay {
            object: Box::new(Self::empty_object(prototype)),
            month: month as u32,
            day: day as u32,
            calendar,
            reference_iso_year: year,
        }))
    }

    /// The reference ISO year of a PlainMonthDay: the supplied year when the month and day are valid in it.
    fn month_day_reference_year(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        month: i32,
        day: i32,
        calendar: CalendarId,
    ) -> Result<i32, JsError> {
        let year_value = args
            .get(REFERENCE_YEAR_ARG_INDEX)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        let year = if year_value.is_undefined() {
            DEFAULT_REFERENCE_ISO_YEAR
        } else {
            self.plain_date_integer(p, year_value)?
        };
        if checked_iso_date(year, month, day).is_some() {
            Ok(year)
        } else if calendar == CalendarId::Iso8601
            && !(crate::temporal_date::MIN_ISO_YEAR..=crate::temporal_date::MAX_ISO_YEAR)
                .contains(&year)
        {
            Ok(DEFAULT_REFERENCE_ISO_YEAR)
        } else {
            Err(self.range_error(p, "Invalid PlainMonthDay".into()))
        }
    }

    /// The receiver as a PlainMonthDay: its month, day, calendar and reference year.
    pub(super) fn plain_month_day_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(u32, u32, CalendarId, i32), JsError> {
        let Some(Cell::TemporalPlainMonthDay {
            month,
            day,
            calendar,
            reference_iso_year,
            ..
        }) = self.heap_reads().get(this)
        else {
            return Err(self.incompatible_calendar_receiver(p));
        };
        Ok((*month, *day, *calendar, *reference_iso_year))
    }

    pub(super) fn plain_month_day_from(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(Native::TemporalPlainMonthDay);
        self.temporal_plain_month_day_from(p, constructor, args)
    }

    pub(super) fn plain_month_day_calendar_id(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (_, _, calendar, _) = self.plain_month_day_receiver(p, this)?;
        Ok(self.allocate_string(calendar.name().into()))
    }

    pub(super) fn plain_month_day_day(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (month, day, calendar, reference_year) = self.plain_month_day_receiver(p, this)?;
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(reference_year, month, day, calendar);
        Ok(Value::number(f64::from(
            calendar_fields.as_ref().map_or(day, |fields| fields.day),
        )))
    }

    pub(super) fn plain_month_day_month_code(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (month, day, calendar, reference_year) = self.plain_month_day_receiver(p, this)?;
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(reference_year, month, day, calendar);
        Ok(self.allocate_string(
            calendar_fields
                .map_or_else(
                    || format!("M{month:0width$}", width = ISO_MONTH_CODE_DIGITS),
                    |fields| fields.month_code,
                )
                .into(),
        ))
    }

    pub(super) fn plain_month_day_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.plain_month_day_receiver(p, this)?;
        self.month_day_equals(p, args, fields)
    }

    pub(super) fn plain_month_day_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.plain_month_day_receiver(p, this)?;
        self.month_day_to_plain_date(p, args, fields)
    }

    pub(super) fn plain_month_day_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (month, day, calendar, reference_year) = self.plain_month_day_receiver(p, this)?;
        self.temporal_plain_month_day_with(p, args, month, day, calendar, reference_year)
    }

    pub(super) fn plain_month_day_value_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.plain_month_day_receiver(p, this)?;
        Err(self.type_error(p, "Cannot convert PlainMonthDay to a number".into()))
    }

    /// Whether another PlainMonthDay names the same month, day, calendar and reference year.
    fn month_day_equals(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        (month, day, calendar, reference_year): (u32, u32, CalendarId, i32),
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(Native::TemporalPlainMonthDay);
        let other = self.temporal_plain_month_day_from(p, constructor, args)?;
        Ok(match self.heap_reads().get(other) {
            Some(Cell::TemporalPlainMonthDay {
                month: other_month,
                day: other_day,
                calendar: other_calendar,
                reference_iso_year: other_year,
                ..
            }) if *other_month == month
                && *other_day == day
                && *other_calendar == calendar
                && *other_year == reference_year =>
            {
                Value::TRUE
            }
            _ => Value::FALSE,
        })
    }

    /// The PlainDate that a PlainMonthDay takes its year from the argument's `year` field.
    fn month_day_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        (month, day, calendar, reference_year): (u32, u32, CalendarId, i32),
    ) -> Result<Value, JsError> {
        let item = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(item) {
            return Err(self.type_error(p, "Invalid PlainDate fields".into()));
        }
        let fields = self.read_fields(p, item, calendar, MONTH_DAY_YEAR_FIELDS)?;
        let year = self.resolve_calendar_year(
            p,
            calendar,
            fields.int(BagField::Year),
            fields.text(BagField::Era),
            fields.int(BagField::EraYear),
        )?;
        let date = self.month_day_date_in_year(p, year, (month, day), reference_year, calendar)?;
        let prototype = self.temporal_prototype(p, TemporalPrototype::PlainDate)?;
        Ok(self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(prototype)),
            year: date.year,
            month: date.month,
            day: date.day,
            calendar,
        }))
    }

    /// The date a PlainMonthDay's month and day fall on in a year of its calendar.
    fn month_day_date_in_year(
        &mut self,
        p: &ResidualProgram,
        year: i32,
        (month, day): (u32, u32),
        reference_year: i32,
        calendar: CalendarId,
    ) -> Result<crate::temporal_date::IsoDate, JsError> {
        if calendar == CalendarId::Iso8601 {
            let day = day.min(iso_days_in_month(year, month as i32).unwrap_or(day as i32) as u32);
            return checked_iso_date(year, month as i32, day as i32)
                .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()));
        }
        let reference = quench_intl::calendar_fields_from_iso(reference_year, month, day, calendar)
            .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        quench_intl::calendar_date_to_iso_with_overflow(
            year,
            reference.month,
            reference.day,
            calendar,
            Overflow::Constrain,
        )
        .and_then(|(year, month, day)| checked_iso_date(year, month as i32, day as i32))
        .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))
    }

    fn temporal_plain_month_day_from(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if let Some(month_day) = self.month_day_from_own_brand(p, constructor, value, options)? {
            return Ok(month_day);
        }
        if let Some(text) = self.heap_reads().string(value) {
            let text = text.host_string().to_owned();
            let (date, calendar) = parse_plain_month_day_string(self, p, &text)?;
            let overflow = self.plain_date_overflow(p, options)?;
            return self.make_plain_month_day_from_iso_date(
                p,
                constructor,
                (date.year, date.month, date.day),
                calendar,
                overflow,
            );
        }
        if !self.is_object_like(value) {
            return Err(self.type_error(p, "Invalid PlainMonthDay".into()));
        }
        if matches!(
            self.heap_reads().get(value),
            Some(
                Cell::TemporalPlainDate { .. }
                    | Cell::TemporalPlainDateTime { .. }
                    | Cell::TemporalZonedDateTime { .. }
            )
        ) {
            return self.month_day_from_date_like(p, constructor, value, options);
        }
        self.temporal_plain_month_day_from_bag(p, constructor, value, options)
    }

    /// A PlainMonthDay argument is copied as it is, after its overflow option is read.
    fn month_day_from_own_brand(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
        options: Value,
    ) -> Result<Option<Value>, JsError> {
        let Some(Cell::TemporalPlainMonthDay {
            month,
            day,
            calendar,
            reference_iso_year,
            ..
        }) = self.heap_reads().get(value)
        else {
            return Ok(None);
        };
        let (month, day, calendar, year) = (*month, *day, *calendar, *reference_iso_year);
        let _ = self.plain_date_overflow(p, options)?;
        self.make_plain_month_day(p, constructor, month, day, calendar, year)
            .map(Some)
    }

    /// A PlainDate, PlainDateTime or ZonedDateTime argument gives its month and day.
    fn month_day_from_date_like(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
        options: Value,
    ) -> Result<Value, JsError> {
        let plain_date_constructor = self.native_value(Native::TemporalPlainDate);
        let date = self.temporal_plain_date_from(p, plain_date_constructor, &[value, options])?;
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, date)?;
        let overflow = self.plain_date_overflow(p, options)?;
        self.make_plain_month_day_from_iso_date(
            p,
            constructor,
            (year, month, day),
            calendar,
            overflow,
        )
    }

    fn make_plain_month_day(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        month: u32,
        day: u32,
        calendar: CalendarId,
        reference_year: i32,
    ) -> Result<Value, JsError> {
        let args = [
            Value::number(f64::from(month)),
            Value::number(f64::from(day)),
            self.allocate_string(calendar.name().into()),
            Value::number(f64::from(reference_year)),
        ];
        self.temporal_plain_month_day_construct(p, &args, constructor)
    }

    fn make_plain_month_day_from_iso_date(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        (year, month, day): (i32, u32, u32),
        calendar: CalendarId,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let fields = quench_intl::calendar_fields_from_iso(year, month, day, calendar);
        let reference = fields.as_ref().and_then(|fields| {
            quench_intl::calendar_reference_date_from_code(
                &fields.month_code,
                fields.day,
                calendar,
                overflow,
            )
        });
        if overflow == Overflow::Reject && fields.is_some() && reference.is_none() {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        let reference = reference.unwrap_or((DEFAULT_REFERENCE_ISO_YEAR, month, day));
        self.make_plain_month_day(
            p,
            constructor,
            reference.1,
            reference.2,
            calendar,
            reference.0,
        )
    }
}
