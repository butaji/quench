use super::*;
use crate::option_read::read_option;
use quench_temporal::Overflow;

#[quench_macros::ext(TemporalDateTimeFieldsVm)]
impl Vm {
    pub(super) fn read_plain_date_time_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        include_zoned_fields: bool,
    ) -> Result<PlainDateTimeFromFields, JsError> {
        let calendar = read_option(self, p, bag, "calendar")?;
        let calendar = self.temporal_calendar_property(p, calendar)?;
        let day = self.plain_date_field(p, bag, "day")?;
        let (era, era_year) = self.read_calendar_era_fields(p, bag, calendar)?;
        let mut time = self.read_leading_time_fields(p, bag)?;
        let month = self.plain_date_field(p, bag, "month")?;
        let month_code = self.plain_date_time_month_code_field(p, bag)?;
        let offset = self.read_trailing_time_fields(p, bag, include_zoned_fields, &mut time)?;
        let time_zone = self.read_time_zone_field(p, bag, include_zoned_fields)?;
        let year = self.plain_date_field(p, bag, "year")?;
        Ok(PlainDateTimeFromFields {
            calendar,
            day,
            month,
            month_code,
            year,
            era,
            era_year,
            time,
            offset,
            time_zone,
        })
    }

    /// The time fields read before `month`, in the conversion module's field order.
    fn read_leading_time_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
    ) -> Result<[Option<i32>; TIME_COMPONENT_COUNT], JsError> {
        let mut time = [None; TIME_COMPONENT_COUNT];
        for (index, name) in crate::temporal_plain_date_time_conversion::TIME_FIELDS
            .iter()
            .take(crate::temporal_plain_date_time_conversion::TIME_FIELDS_BEFORE_MONTH)
            .enumerate()
        {
            time[index] = self.plain_date_field(p, bag, name)?;
        }
        Ok(time)
    }

    /// The time fields read after `month`, and the offset that precedes `second` when zoned.
    fn read_trailing_time_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        include_zoned_fields: bool,
        time: &mut [Option<i32>; TIME_COMPONENT_COUNT],
    ) -> Result<Option<String>, JsError> {
        let mut offset = None;
        for (index, name) in crate::temporal_plain_date_time_conversion::TIME_FIELDS
            .iter()
            .enumerate()
            .skip(crate::temporal_plain_date_time_conversion::TIME_FIELDS_BEFORE_MONTH)
        {
            if include_zoned_fields && *name == "second" {
                let value = read_option(self, p, bag, "offset")?;
                if !value.is_undefined() {
                    if !self.is_string(value) && !self.is_object_like(value) {
                        return Err(self.type_error(p, "Invalid offset".into()));
                    }
                    offset = Some(self.to_string(p, value)?.clone());
                }
            }
            time[index] = self.plain_date_field(p, bag, name)?;
        }
        Ok(offset)
    }

    fn read_time_zone_field(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        include_zoned_fields: bool,
    ) -> Result<Option<String>, JsError> {
        if !include_zoned_fields {
            return Ok(None);
        }
        let value = read_option(self, p, bag, "timeZone")?;
        if value.is_undefined() {
            Ok(None)
        } else if self.is_string(value) {
            Ok(Some(self.to_string(p, value)?))
        } else {
            Err(self.type_error(p, "Invalid time zone".into()))
        }
    }

    fn plain_date_field(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        name: &str,
    ) -> Result<Option<i32>, JsError> {
        let value = read_option(self, p, bag, name)?;
        self.plain_date_optional_integer(p, value)
    }

    pub(super) fn plain_date_time_month_code_field(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
    ) -> Result<Option<i32>, JsError> {
        let value = read_option(self, p, bag, "monthCode")?;
        self.plain_date_time_month_code_from_value(p, value)
    }

    pub(super) fn plain_date_time_month_code_from_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<i32>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        let primitive = if self.is_string(value) {
            value
        } else if self.is_object_like(value) {
            self.to_primitive(p, value, "string")?
        } else {
            return Err(self.type_error(p, "Invalid monthCode".into()));
        };
        let Some(text) = self.heap_reads().string(primitive) else {
            return Err(self.type_error(p, "Invalid monthCode".into()));
        };
        crate::temporal_date::parse_iso_month_code_syntax(text.host_string())
            .map(Some)
            .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
    }

    pub(super) fn resolve_plain_date_time_fields(
        &mut self,
        p: &ResidualProgram,
        fields: PlainDateTimeFromFields,
        overflow: Overflow,
        validate_time_bounds: bool,
    ) -> Result<(i32, u32, u32, CalendarId, [i32; TIME_COMPONENT_COUNT]), JsError> {
        let year = self.resolve_calendar_year(
            p,
            fields.calendar,
            fields.year,
            fields.era.as_deref(),
            fields.era_year,
        )?;
        let day = fields
            .day
            .ok_or_else(|| self.type_error(p, "Missing day".into()))?;
        let month_code = fields
            .month_code
            .map(|month| self.calendarized_month_code(p, month, fields.calendar, year, overflow))
            .transpose()?;
        let month = self.temporal_month(p, fields.month, month_code)?;
        let date =
            self.resolved_plain_date_time_date(p, year, month, day, fields.calendar, overflow)?;
        let time = self.resolve_plain_date_time_time(p, fields.time, overflow)?;
        if validate_time_bounds {
            crate::temporal_plain_date_time_conversion::validate_bounds(
                self, p, date.year, date.month, date.day, time,
            )?;
        }
        Ok((date.year, date.month, date.day, fields.calendar, time))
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
        fields: [Option<i32>; 6],
        overflow: Overflow,
    ) -> Result<[i32; 6], JsError> {
        let time = fields
            .into_iter()
            .zip(crate::temporal_plain_date_time_conversion::TIME_LIMITS)
            .map(|(value, limit)| {
                let value = value.unwrap_or_default();
                if overflow == Overflow::Constrain {
                    value.clamp(0, limit)
                } else {
                    value
                }
            })
            .collect::<Vec<_>>();
        let [hour, microsecond, millisecond, minute, nanosecond, second] =
            <[i32; 6]>::try_from(time).map_err(|_| JsError("invalid time field width".into()))?;
        let time = [hour, minute, second, millisecond, microsecond, nanosecond];
        self.validate_plain_date_time_time(p, &time)?;
        Ok(time)
    }
}
