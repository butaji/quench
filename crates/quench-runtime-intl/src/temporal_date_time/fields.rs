use super::*;
use crate::option_read::read_option;
use quench_temporal::Overflow;

/// The fields a PlainDateTime property bag reads, in the order the spec reads them.
const DATE_TIME_BAG_FIELDS: BagSpec = &[
    (BagField::Day, BagConversion::Integer),
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Hour, BagConversion::Integer),
    (BagField::Microsecond, BagConversion::Integer),
    (BagField::Millisecond, BagConversion::Integer),
    (BagField::Minute, BagConversion::Integer),
    (BagField::Month, BagConversion::Integer),
    (BagField::MonthCode, BagConversion::MonthCode),
    (BagField::Nanosecond, BagConversion::Integer),
    (BagField::Second, BagConversion::Integer),
    (BagField::Year, BagConversion::Integer),
];

/// The zoned PlainDateTime property bag: the plain fields, with an offset before `second` and a
/// time zone after it.
const ZONED_DATE_TIME_BAG_FIELDS: BagSpec = &[
    (BagField::Day, BagConversion::Integer),
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Hour, BagConversion::Integer),
    (BagField::Microsecond, BagConversion::Integer),
    (BagField::Millisecond, BagConversion::Integer),
    (BagField::Minute, BagConversion::Integer),
    (BagField::Month, BagConversion::Integer),
    (BagField::MonthCode, BagConversion::MonthCode),
    (BagField::Nanosecond, BagConversion::Integer),
    (BagField::Offset, BagConversion::Offset),
    (BagField::Second, BagConversion::Integer),
    (BagField::TimeZone, BagConversion::TimeZone),
    (BagField::Year, BagConversion::Integer),
];

#[quench_macros::ext(TemporalDateTimeFieldsVm)]
impl Vm {
    /// The calendar and the fields a PlainDateTime property bag supplies. A zoned read also takes
    /// the offset and time zone.
    pub(super) fn read_plain_date_time_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        include_zoned_fields: bool,
    ) -> Result<(CalendarId, BagFields), JsError> {
        let calendar = read_option(self, p, bag, "calendar")?;
        let calendar = self.temporal_calendar_property(p, calendar)?;
        let spec = if include_zoned_fields {
            ZONED_DATE_TIME_BAG_FIELDS
        } else {
            DATE_TIME_BAG_FIELDS
        };
        let fields = self.read_fields(p, bag, calendar, spec)?;
        Ok((calendar, fields))
    }

    /// Resolves the calendar fields and time of a PlainDateTime to an ISO date and time.
    pub(super) fn resolve_plain_date_time_fields(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        fields: BagFields,
        overflow: Overflow,
        validate_time_bounds: bool,
    ) -> Result<(i32, u32, u32, CalendarId, [i32; TIME_COMPONENT_COUNT]), JsError> {
        let year = self.resolve_calendar_year(
            p,
            calendar,
            fields.int(BagField::Year),
            fields.text(BagField::Era),
            fields.int(BagField::EraYear),
        )?;
        let day = fields
            .int(BagField::Day)
            .ok_or_else(|| self.type_error(p, "Missing day".into()))?;
        let month_code = fields
            .code(BagField::MonthCode)
            .map(|month| self.calendarized_month_code(p, month, calendar, year, overflow))
            .transpose()?;
        let month = self.temporal_month(p, fields.int(BagField::Month), month_code)?;
        let date = self.resolved_plain_date_time_date(p, year, month, day, calendar, overflow)?;
        let time = self.resolve_plain_date_time_time(p, fields.time(), overflow)?;
        if validate_time_bounds {
            crate::temporal_plain_date_time_conversion::validate_bounds(
                self, p, date.year, date.month, date.day, time,
            )?;
        }
        Ok((date.year, date.month, date.day, calendar, time))
    }

    /// Converts resolved calendar fields to an ISO date, constraining or rejecting them.
    fn resolved_plain_date_time_date(
        &mut self,
        p: &ResidualProgram,
        year: i32,
        month: i32,
        day: i32,
        calendar: CalendarId,
        overflow: Overflow,
    ) -> Result<IsoDate, JsError> {
        if month < 1 || day < 1 {
            return Err(self.range_error(p, "Invalid PlainDateTime".into()));
        }
        let iso = quench_intl::calendar_date_to_iso_with_overflow(
            year,
            month as u32,
            day as u32,
            calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))
    }

    fn resolve_plain_date_time_time(
        &mut self,
        p: &ResidualProgram,
        fields: [Option<i32>; TIME_COMPONENT_COUNT],
        overflow: Overflow,
    ) -> Result<[i32; TIME_COMPONENT_COUNT], JsError> {
        let time = std::array::from_fn(|index| {
            let value = fields[index].unwrap_or_default();
            if overflow == Overflow::Constrain {
                value.clamp(0, TIME_LIMIT_BY_FIELD[index])
            } else {
                value
            }
        });
        self.validate_plain_date_time_time(p, &time)?;
        Ok(time)
    }
}
