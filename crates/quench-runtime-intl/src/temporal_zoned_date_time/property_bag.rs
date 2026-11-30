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
        let calendar_atom = self.intern_atom("calendar");
        let calendar_value = self.get_property(p, value, calendar_atom)?;
        let calendar = match self.heap_reads().get(calendar_value) {
            None if calendar_value.is_undefined() => "iso8601".to_owned(),
            _ if let Some(value) = self.heap_reads().string(calendar_value)  => {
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
        let day = self.temporal_date_bag_field(p, value, "day")?;
        let (era, era_year) = self.read_calendar_era_fields(p, value, &calendar)?;
        let hour = self.temporal_date_bag_field(p, value, "hour")?;
        let microsecond = self.temporal_date_bag_field(p, value, "microsecond")?;
        let millisecond = self.temporal_date_bag_field(p, value, "millisecond")?;
        let minute = self.temporal_date_bag_field(p, value, "minute")?;
        let month = self.temporal_date_bag_field(p, value, "month")?;
        let month_code = self.plain_date_time_month_code_field(p, value)?;
        let nanosecond = self.temporal_date_bag_field(p, value, "nanosecond")?;
        let offset_atom = self.intern_atom("offset");
        let offset_value = self.get_property(p, value, offset_atom)?;
        let offset = if offset_value.is_undefined() {
            None
        } else {
            if !self.heap_reads().is_string(offset_value)
                && !self.is_object_like(offset_value)
            {
                return Err(self.type_error(p, "Invalid offset".into()));
            }
            let offset = self.to_string(p, offset_value)?;
            if !quench_temporal::valid_timezone_offset(&offset) {
                return Err(self.range_error(p, "Invalid offset".into()));
            }
            Some(offset)
        };
        let second = self.temporal_date_bag_field(p, value, "second")?;
        let timezone_atom = self.intern_atom("timeZone");
        let timezone_value = self.get_property(p, value, timezone_atom)?;
        let timezone = self.temporal_timezone_id(p, timezone_value)?;
        let year_atom = self.intern_atom("year");
        let year_value = self.get_property(p, value, year_atom)?;
        let year = self.plain_date_optional_integer(p, year_value)?;
        let options = self.temporal_zoned_date_time_options(p, options)?;
        let Some(day) = day else {
            return Err(self.type_error(p, "Missing ZonedDateTime field".into()));
        };
        let year = self.resolve_calendar_year(p, &calendar, year, era.as_deref(), era_year)?;
        let month_code = month_code
            .map(|code| {
                self.calendarized_month_code(
                    p,
                    code,
                    &calendar,
                    year,
                    options.overflow == "constrain",
                )
            })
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
            &calendar,
            options.overflow == "constrain",
        )
        .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))?;
        let date = crate::temporal_date::checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
            .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))?;
        let time = [
            hour.unwrap_or(0) as u32,
            minute.unwrap_or(0) as u32,
            second.unwrap_or(0) as u32,
            millisecond.unwrap_or(0) as u32,
            microsecond.unwrap_or(0) as u32,
            nanosecond.unwrap_or(0) as u32,
        ];
        let local_epoch = local_epoch_from_iso_fields(date, time);
        let offset = if let Some(offset) = offset {
            if !quench_temporal::valid_timezone_offset(&offset) {
                return Err(self.range_error(p, "Invalid offset".into()));
            }
            Some(
                parse_offset_nanoseconds(&offset)
                    .ok_or_else(|| self.range_error(p, "Invalid offset".into()))?,
            )
        } else {
            None
        };
        let epoch_nanoseconds = resolve_zoned_local_epoch(
            date,
            time,
            &timezone,
            local_epoch,
            offset,
            false,
            false,
            &options.offset,
            &options.disambiguation,
        )
        .ok_or_else(|| self.range_error(p, "Offset does not match time zone".into()))?;
        Ok(ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone: timezone,
            calendar,
        })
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

