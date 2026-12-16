use super::*;
use crate::option_read::{first_defined_option, read_overflow};
use quench_temporal::Overflow;

/// The fields a PlainDateTime `with` call may replace, in the order the spec reads them.
const DATE_TIME_WITH_FIELDS: BagSpec = &[
    (BagField::Day, BagConversion::PositiveInteger),
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Hour, BagConversion::Integer),
    (BagField::Microsecond, BagConversion::Integer),
    (BagField::Millisecond, BagConversion::Integer),
    (BagField::Minute, BagConversion::Integer),
    (BagField::Month, BagConversion::PositiveInteger),
    (BagField::MonthCode, BagConversion::Text),
    (BagField::Nanosecond, BagConversion::Integer),
    (BagField::Second, BagConversion::Integer),
    (BagField::Year, BagConversion::Integer),
];

/// The calendar and time fields a `with` call starts from and replaces.
struct DateTimeWith {
    year: i32,
    month: i32,
    day: i32,
    time: [i32; TIME_COMPONENT_COUNT],
    month_code: Option<String>,
    era: Option<String>,
    era_year: Option<i32>,
    month_provided: bool,
    year_provided: bool,
    era_provided: bool,
    era_year_provided: bool,
    recognized: bool,
}

#[quench_macros::ext(TemporalDateTimeWithVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let changes = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.validate_date_time_with_changes(p, changes)?;
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(date.year, date.month, date.day, calendar);
        let fields = self.read_fields(p, changes, calendar, DATE_TIME_WITH_FIELDS)?;
        let mut with = date_time_with_base(date, time, &calendar_fields, &fields);
        let base_year = with.year;
        self.resolve_date_time_with_year(p, calendar, &mut with, base_year, &calendar_fields)?;
        if !with.recognized {
            return Err(self.type_error(p, "Insufficient date-time data".into()));
        }
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let options_primitive = !options.is_undefined() && !self.is_object_like(options);
        let overflow = read_overflow(self, p, options, options_primitive)?;
        let month = self.date_time_with_month(p, &with, calendar, overflow, &calendar_fields)?;
        self.finish_date_time_with(p, &with, month, calendar, overflow, options_primitive)
    }

    /// Resolves the year a `with` call ends with, and the month code it inherits when the year moved.
    fn resolve_date_time_with_year(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        with: &mut DateTimeWith,
        base_year: i32,
        calendar_fields: &Option<quench_intl::CalendarDate>,
    ) -> Result<(), JsError> {
        if (with.era_provided || with.era_year_provided) && !with.year_provided {
            with.year =
                self.resolve_calendar_year(p, calendar, None, with.era.as_deref(), with.era_year)?;
        }
        if !with.month_provided && with.month_code.is_none() && with.year != base_year {
            with.month_code = calendar_fields
                .as_ref()
                .map(|fields| fields.month_code.clone());
        }
        Ok(())
    }

    /// Builds the date a `with` call names, then validates the time and creates the PlainDateTime.
    fn finish_date_time_with(
        &mut self,
        p: &ResidualProgram,
        with: &DateTimeWith,
        month: i32,
        calendar: CalendarId,
        overflow: Overflow,
        options_primitive: bool,
    ) -> Result<Value, JsError> {
        let date = with_iso_date(p, self, with, month, calendar, overflow)?;
        let mut time = with.time;
        if overflow == Overflow::Constrain {
            for (value, limit) in time.iter_mut().zip(TIME_LIMIT_BY_FIELD) {
                *value = (*value).clamp(0, limit);
            }
        }
        self.validate_plain_date_time_time(p, &time)?;
        crate::temporal_plain_date_time_conversion::validate_bounds(
            self, p, date.year, date.month, date.day, time,
        )?;
        if options_primitive {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
        self.make_plain_date_time(
            p,
            constructor,
            date.year,
            date.month,
            date.day,
            calendar,
            time,
        )
    }

    pub(super) fn temporal_plain_date_time_with_calendar(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (date, time, _) = self.temporal_plain_date_time_slots(p, this)?;
        let calendar_value = args.first().copied().unwrap_or(Value::UNDEFINED);
        if calendar_value.is_undefined() {
            return Err(self.type_error(p, "Missing calendar".into()));
        }
        let calendar = match self.heap_reads().get(calendar_value) {
            _ if let Some(value) = self.heap_reads().string(calendar_value) => {
                crate::temporal_date_parse::calendar_identifier_from_string(value.host_string())
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?
            }
            Some(
                Cell::TemporalPlainDate { calendar, .. }
                | Cell::TemporalPlainDateTime { calendar, .. }
                | Cell::TemporalPlainMonthDay { calendar, .. }
                | Cell::TemporalPlainYearMonth { calendar, .. }
                | Cell::TemporalZonedDateTime { calendar, .. },
            ) => *calendar,
            _ => return Err(self.type_error(p, "Invalid calendar".into())),
        };
        let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
        self.make_plain_date_time(
            p,
            constructor,
            date.year,
            date.month,
            date.day,
            calendar,
            time.map(|value| value as i32),
        )
    }

    pub(super) fn temporal_plain_date_time_with_plain_time(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (date, _, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, value)?;
        crate::temporal_plain_date_time_conversion::validate_bounds(
            self, p, date.year, date.month, date.day, time,
        )?;
        let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
        self.make_plain_date_time(
            p,
            constructor,
            date.year,
            date.month,
            date.day,
            calendar,
            time,
        )
    }

    /// Rejects a `with` bag that is not a plain object, or that carries a calendar or time zone.
    fn validate_date_time_with_changes(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
    ) -> Result<(), JsError> {
        let is_plain_time = self
            .heap_reads()
            .object_record(changes)
            .is_some_and(|object| self.is_temporal_prototype(object.proto(), TemporalPrototype::PlainTime));
        if !self.is_object_like(changes)
            || self.heap_reads().array(changes).is_some()
            || is_plain_time
            || matches!(
                self.heap_reads().get(changes),
                Some(
                    Cell::TemporalPlainDate { .. }
                        | Cell::TemporalPlainDateTime { .. }
                        | Cell::TemporalPlainMonthDay { .. }
                        | Cell::TemporalPlainYearMonth { .. }
                        | Cell::TemporalZonedDateTime { .. }
                )
            )
        {
            return Err(self.type_error(p, "Invalid date-time".into()));
        }
        if let Some(name) = first_defined_option(self, p, changes, &["calendar", "timeZone"])? {
            return Err(self.type_error(p, format!("Invalid {name}")));
        }
        Ok(())
    }

    /// The month a `with` call ends with, merging `month` and `monthCode`.
    fn date_time_with_month(
        &mut self,
        p: &ResidualProgram,
        with: &DateTimeWith,
        calendar: CalendarId,
        overflow: Overflow,
        calendar_fields: &Option<quench_intl::CalendarDate>,
    ) -> Result<i32, JsError> {
        let month_code = match with.month_code.as_deref() {
            Some(text) => {
                Some(self.parse_plain_date_month_code(p, text, calendar, with.year, overflow)?)
            }
            None => None,
        };
        let mut month = with.month;
        if let Some(code_month) = month_code {
            if with.month_provided && month != code_month {
                return Err(self.range_error(p, "Month mismatch".into()));
            }
            if !with.month_provided {
                month = code_month;
            }
        }
        Ok(if overflow == Overflow::Constrain {
            month.clamp(
                1,
                calendar_fields
                    .as_ref()
                    .map_or(crate::temporal_date::ISO_MONTHS_PER_YEAR, |fields| {
                        fields.months_in_year as i32
                    }),
            )
        } else {
            month
        })
    }
}

/// The ISO date a `with` call names, constrained or rejected as its overflow option asks.
fn with_iso_date(
    p: &ResidualProgram,
    vm: &mut Vm,
    with: &DateTimeWith,
    month: i32,
    calendar: CalendarId,
    overflow: Overflow,
) -> Result<IsoDate, JsError> {
    let iso = quench_intl::calendar_date_to_iso_with_overflow(
        with.year,
        month as u32,
        with.day as u32,
        calendar,
        overflow,
    )
    .ok_or_else(|| vm.range_error(p, "Invalid PlainDateTime".into()))?;
    checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
        .ok_or_else(|| vm.range_error(p, "Invalid PlainDateTime".into()))
}

/// The `with` state: the receiver's fields in its calendar, with each field the bag supplies replaced.
fn date_time_with_base(
    date: IsoDate,
    time: [u32; TIME_COMPONENT_COUNT],
    calendar_fields: &Option<quench_intl::CalendarDate>,
    fields: &BagFields,
) -> DateTimeWith {
    let base_year = calendar_fields
        .as_ref()
        .map_or(date.year, |fields| fields.year);
    let base_month = calendar_fields
        .as_ref()
        .map_or(date.month as i32, |fields| fields.month as i32);
    let base_day = calendar_fields
        .as_ref()
        .map_or(date.day as i32, |fields| fields.day as i32);
    let base_time = time.map(|value| value as i32);
    let supplied_time = fields.time();
    DateTimeWith {
        year: fields.int(BagField::Year).unwrap_or(base_year),
        month: fields.int(BagField::Month).unwrap_or(base_month),
        day: fields.int(BagField::Day).unwrap_or(base_day),
        time: std::array::from_fn(|index| supplied_time[index].unwrap_or(base_time[index])),
        month_code: fields.text(BagField::MonthCode).map(str::to_owned),
        era: fields.text(BagField::Era).map(str::to_owned),
        era_year: fields.int(BagField::EraYear),
        month_provided: fields.int(BagField::Month).is_some(),
        year_provided: fields.int(BagField::Year).is_some(),
        era_provided: fields.text(BagField::Era).is_some(),
        era_year_provided: fields.int(BagField::EraYear).is_some(),
        recognized: !fields.is_empty(),
    }
}
