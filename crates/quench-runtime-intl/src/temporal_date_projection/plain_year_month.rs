use super::*;
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;

pub(super) mod from;
use from::TemporalPlainYearMonthFromVm;
mod with;
mod helpers;
use quench_temporal::{Arithmetic, DifferenceDirection, Overflow};
use with::TemporalPlainYearMonthWithVm;
use helpers::TemporalPlainYearMonthHelpersVm;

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
            if fields.map_or_else(|| quench_temporal::is_leap_year(year), |fields| fields.is_leap_year) {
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
}
