use super::*;
use crate::option_read::read_option;
use quench_temporal::Overflow;

/// The fields of a ZonedDateTime property bag, in the order the spec reads them.
const ZONED_BAG_FIELDS: BagSpec = &[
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
    (BagField::Offset, BagConversion::ValidOffset),
    (BagField::Second, BagConversion::Integer),
    (BagField::TimeZone, BagConversion::ZoneId),
    (BagField::Year, BagConversion::Integer),
];

#[quench_macros::ext(TemporalZonedDateTimePropertyBagVm)]
impl Vm {
    fn temporal_zoned_date_time_property_bag(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<ZonedDateTimeRecord, JsError> {
        let calendar = read_option(self, p, value, "calendar")?;
        let calendar = self.temporal_calendar_property(p, calendar)?;
        let fields = self.read_fields(p, value, calendar, ZONED_BAG_FIELDS)?;
        let options = self.temporal_zoned_date_time_options(p, options)?;
        self.zoned_bag_record(p, calendar, &fields, &options)
    }

    /// The zoned date-time a property bag's fields name, with its options applied.
    fn zoned_bag_record(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        fields: &BagFields,
        options: &ZonedDateTimeOptions,
    ) -> Result<ZonedDateTimeRecord, JsError> {
        let date = self.zoned_bag_date(p, calendar, fields, options)?;
        let time = fields.time().map(|field| field.unwrap_or(0) as u32);
        let offset = fields.text(BagField::Offset).map(str::to_owned);
        let Some(timezone) = fields.text(BagField::TimeZone).map(str::to_owned) else {
            return Err(self.type_error(p, "Invalid time zone".into()));
        };
        let epoch_nanoseconds =
            self.bag_epoch_nanoseconds(p, date, time, &timezone, offset, options)?;
        Ok(ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone: timezone,
            calendar,
        })
    }

    /// The calendar date a property bag's day, year and month fields resolve to.
    fn zoned_bag_date(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        fields: &BagFields,
        options: &ZonedDateTimeOptions,
    ) -> Result<crate::temporal_date::IsoDate, JsError> {
        let day = fields
            .int(BagField::Day)
            .ok_or_else(|| self.type_error(p, "Missing ZonedDateTime field".into()))?;
        let year = self.resolve_calendar_year(
            p,
            calendar,
            fields.int(BagField::Year),
            fields.text(BagField::Era),
            fields.int(BagField::EraYear),
        )?;
        self.resolve_bag_date(
            p,
            BagDate {
                calendar,
                year,
                month: fields.int(BagField::Month),
                month_code: fields.code(BagField::MonthCode),
                day,
                overflow: options.overflow,
            },
        )
    }

    /// The ISO date of a property bag's calendar fields, checked against the calendar's month
    /// and day ranges and the monthCode, if one was read.
    fn resolve_bag_date(
        &mut self,
        p: &ResidualProgram,
        bag: BagDate,
    ) -> Result<crate::temporal_date::IsoDate, JsError> {
        let BagDate {
            calendar,
            year,
            month,
            month_code,
            day,
            overflow,
        } = bag;
        let month_code = month_code
            .map(|code| self.calendarized_month_code(p, code, calendar, year, overflow))
            .transpose()?;
        let Some(month) = month.or(month_code) else {
            return Err(self.type_error(p, "Missing ZonedDateTime field".into()));
        };
        if month < 1 || day < 1 {
            return Err(self.range_error(p, "Invalid ZonedDateTime".into()));
        }
        if month_code.is_some_and(|month_code| month_code != month) {
            return Err(self.range_error(p, "month and monthCode must agree".into()));
        }
        let iso = quench_intl::calendar_date_to_iso_with_overflow(
            year,
            month as u32,
            day as u32,
            calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))?;
        crate::temporal_date::checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
            .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))
    }

    /// The epoch nanoseconds of a property bag's local date and time in its time zone.
    fn bag_epoch_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        date: crate::temporal_date::IsoDate,
        time: [u32; ZONED_TIME_FIELD_COUNT],
        time_zone: &str,
        offset: Option<String>,
        options: &ZonedDateTimeOptions,
    ) -> Result<i128, JsError> {
        let local_epoch = local_epoch_from_iso_fields(date, time);
        let offset = match offset {
            Some(offset) => Some(
                parse_offset_nanoseconds(&offset)
                    .ok_or_else(|| self.range_error(p, "Invalid offset".into()))?,
            ),
            None => None,
        };
        resolve_zoned_local_epoch(
            date,
            time,
            time_zone,
            local_epoch,
            offset,
            false,
            false,
            &options.offset,
            &options.disambiguation,
        )
        .ok_or_else(|| self.range_error(p, "Offset does not match time zone".into()))
    }
}

/// The calendar fields that resolve to an ISO date in a property bag.
struct BagDate {
    calendar: CalendarId,
    year: i32,
    month: Option<i32>,
    month_code: Option<i32>,
    day: i32,
    overflow: Overflow,
}
