use super::*;

#[quench_macros::ext(TemporalZonedDateTimePropertyBagVm)]
impl Vm {
    fn get_option_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        name: &str,
    ) -> Result<Value, JsError> {
        let atom = self.intern_atom(name);
        self.get_property(p, object, atom)
    }

    fn temporal_zoned_date_time_property_bag(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<ZonedDateTimeRecord, JsError> {
        let calendar = self.read_zoned_bag_calendar(p, value)?;
        let (day, era, era_year) = self.read_bag_day_and_era(p, value, &calendar)?;
        let hour = self.temporal_date_bag_field(p, value, "hour")?;
        let microsecond = self.temporal_date_bag_field(p, value, "microsecond")?;
        let millisecond = self.temporal_date_bag_field(p, value, "millisecond")?;
        let minute = self.temporal_date_bag_field(p, value, "minute")?;
        let month = self.temporal_date_bag_field(p, value, "month")?;
        let month_code = self.plain_date_time_month_code_field(p, value)?;
        let nanosecond = self.temporal_date_bag_field(p, value, "nanosecond")?;
        let (offset, second) = self.read_bag_offset_and_second(p, value)?;
        let (timezone, year) = self.read_bag_zone_and_year(p, value)?;
        let options = self.temporal_zoned_date_time_options(p, options)?;
        let day = day.ok_or_else(|| self.type_error(p, "Missing ZonedDateTime field".into()))?;
        let year = self.resolve_calendar_year(p, &calendar, year, era.as_deref(), era_year)?;
        let date = self.resolve_bag_date(
            p,
            BagDate {
                calendar: &calendar,
                year,
                month,
                month_code,
                day,
                constrain: options.overflow == "constrain",
            },
        )?;
        let time = bag_time_fields(hour, minute, second, millisecond, microsecond, nanosecond);
        let epoch_nanoseconds =
            self.bag_epoch_nanoseconds(p, date, time, &timezone, offset, &options)?;
        Ok(ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone: timezone,
            calendar,
        })
    }

    /// The `calendar` field of a property bag: an ISO default, a calendar identifier string, or
    /// the calendar of a Temporal object.
    fn read_zoned_bag_calendar(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        let calendar_atom = self.intern_atom("calendar");
        let calendar_value = self.get_property(p, value, calendar_atom)?;
        let calendar = match self.heap_reads().get(calendar_value) {
            None if calendar_value.is_undefined() => "iso8601".to_owned(),
            _ if let Some(value) = self.heap_reads().string(calendar_value) => {
                crate::temporal_date_parse::calendar_identifier_from_string(value.host_string())
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?
            }
            Some(Cell::TemporalPlainDate { calendar, .. })
            | Some(Cell::TemporalPlainDateTime { calendar, .. })
            | Some(Cell::TemporalPlainMonthDay { calendar, .. })
            | Some(Cell::TemporalPlainYearMonth { calendar, .. })
            | Some(Cell::TemporalZonedDateTime { calendar, .. }) => calendar.to_string(),
            _ => return Err(self.type_error(p, "Invalid calendar".into())),
        };
        Ok(calendar)
    }

    /// The `day` field of a property bag, then its era fields for the calendar.
    fn read_bag_day_and_era(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        calendar: &str,
    ) -> Result<(Option<i32>, Option<String>, Option<i32>), JsError> {
        let day = self.temporal_date_bag_field(p, value, "day")?;
        let (era, era_year) = self.read_calendar_era_fields(p, value, calendar)?;
        Ok((day, era, era_year))
    }

    /// The `offset` field of a property bag, then its `second` field.
    fn read_bag_offset_and_second(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(Option<String>, Option<i32>), JsError> {
        let offset = self.read_bag_offset(p, value)?;
        let second = self.temporal_date_bag_field(p, value, "second")?;
        Ok((offset, second))
    }

    /// The `offset` field of a property bag, validated as an offset string when present.
    fn read_bag_offset(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<String>, JsError> {
        let offset_atom = self.intern_atom("offset");
        let offset_value = self.get_property(p, value, offset_atom)?;
        if offset_value.is_undefined() {
            return Ok(None);
        }
        if !self.heap_reads().is_string(offset_value) && !self.is_object_like(offset_value) {
            return Err(self.type_error(p, "Invalid offset".into()));
        }
        let offset = self.to_string(p, offset_value)?;
        if !quench_temporal::valid_timezone_offset(&offset) {
            return Err(self.range_error(p, "Invalid offset".into()));
        }
        Ok(Some(offset))
    }

    /// The `timeZone` and `year` fields of a property bag, read after its clock fields.
    fn read_bag_zone_and_year(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(String, Option<i32>), JsError> {
        let timezone_atom = self.intern_atom("timeZone");
        let timezone_value = self.get_property(p, value, timezone_atom)?;
        let timezone = self.temporal_timezone_id(p, timezone_value)?;
        let year = self.temporal_date_bag_field(p, value, "year")?;
        Ok((timezone, year))
    }

    /// The ISO date of a property bag's calendar fields, checked against the calendar's month
    /// and day ranges and the monthCode, if one was read.
    fn resolve_bag_date(
        &mut self,
        p: &ResidualProgram,
        bag: BagDate<'_>,
    ) -> Result<crate::temporal_date::IsoDate, JsError> {
        let BagDate {
            calendar,
            year,
            month,
            month_code,
            day,
            constrain,
        } = bag;
        let month_code = month_code
            .map(|code| self.calendarized_month_code(p, code, calendar, year, constrain))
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
            constrain,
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

    fn temporal_date_bag_field(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        name: &str,
    ) -> Result<Option<i32>, JsError> {
        let atom = self.intern_atom(name);
        let value = self.get_property(p, value, atom)?;
        if value.is_undefined() {
            return Ok(None);
        }
        self.plain_date_optional_integer(p, value)
    }
}

/// The calendar fields that resolve to an ISO date in a property bag.
struct BagDate<'a> {
    calendar: &'a str,
    year: i32,
    month: Option<i32>,
    month_code: Option<i32>,
    day: i32,
    constrain: bool,
}

/// The time of a property bag's fields, each defaulting to zero.
fn bag_time_fields(
    hour: Option<i32>,
    minute: Option<i32>,
    second: Option<i32>,
    millisecond: Option<i32>,
    microsecond: Option<i32>,
    nanosecond: Option<i32>,
) -> [u32; ZONED_TIME_FIELD_COUNT] {
    [hour, minute, second, millisecond, microsecond, nanosecond]
        .map(|field| field.unwrap_or(0) as u32)
}
