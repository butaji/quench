use super::*;

#[quench_macros::ext(TemporalZonedDateTimeStringVm)]
impl Vm {
    fn temporal_zoned_date_time_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        options: ZonedDateTimeStringOptions,
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let epoch = receiver.epoch_nanoseconds;
        let time_zone = receiver.time_zone;
        let calendar = receiver.calendar;
        let epoch = round_zoned_date_time_epoch(epoch, &time_zone, &options)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let fields = zoned_date_time_fields(epoch, &time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let offset = timezone_offset_nanoseconds(&time_zone, epoch)
            .ok_or_else(|| self.range_error(p, "Invalid time zone".into()))?;
        let fractional = fields[ZONED_FIELD_MILLISECOND] * NANOSECONDS_PER_MILLISECOND as i32
            + fields[ZONED_FIELD_MICROSECOND] * NANOSECONDS_PER_MICROSECOND as i32
            + fields[ZONED_FIELD_NANOSECOND];
        let fraction = zoned_fraction_text(fractional, &options);
        let calendar_annotation = format_calendar_annotation(&calendar, &options.calendar_name);
        let zone_annotation = format_time_zone_annotation(&time_zone, &options.time_zone_name);
        let time = format_zoned_time(&fields, &fraction, options.smallest_unit.as_deref());
        let offset = if options.offset == "never" {
            String::new()
        } else {
            format_offset_nanoseconds(time_zone_display_offset(&time_zone, offset))
        };
        let result = format!(
            "{}-{:02}-{:02}T{time}{offset}{zone_annotation}{calendar_annotation}",
            format_iso_year(fields[ZONED_FIELD_YEAR]),
            fields[ZONED_FIELD_MONTH],
            fields[ZONED_FIELD_DAY],
        );
        Ok(self.allocate_string(result.into()))
    }

    fn temporal_zoned_date_time_string_options(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<ZonedDateTimeStringOptions, JsError> {
        if value.is_undefined() {
            return Ok(ZonedDateTimeStringOptions::default());
        }
        if !self.is_object_like(value) {
            return Err(self.type_error(p, "Options must be an object".into()));
        }
        let calendar_name = self.temporal_option_string(p, value, "calendarName")?;
        let fractional_value = self.get_option_property(p, value, "fractionalSecondDigits")?;
        let fractional_is_number = fractional_value.as_number().is_some();
        let fractional_text = self.option_text(p, fractional_value)?;
        let offset = self.temporal_option_string(p, value, "offset")?;
        let rounding_mode = self.temporal_option_string(p, value, "roundingMode")?;
        let smallest_unit = self
            .temporal_option_string(p, value, "smallestUnit")?
            .map(|unit| normalize_smallest_unit(&unit).to_owned());
        let time_zone_name = self.temporal_option_string(p, value, "timeZoneName")?;
        let fractional = self.parse_fractional_second_digits(
            p,
            fractional_text.as_deref(),
            fractional_is_number,
        )?;
        let options = ZonedDateTimeStringOptions {
            calendar_name: calendar_name.unwrap_or_else(|| "auto".into()),
            fractional_second_digits: fractional,
            offset: offset.unwrap_or_else(|| "auto".into()),
            rounding_mode: rounding_mode.unwrap_or_else(|| "trunc".into()),
            smallest_unit,
            time_zone_name: time_zone_name.unwrap_or_else(|| "auto".into()),
        };
        if !zoned_string_options_are_valid(&options) {
            return Err(self.range_error(p, "Invalid ZonedDateTime string option".into()));
        }
        Ok(options)
    }

    /// The text of an option value, or `None` when the value is undefined.
    fn option_text(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<String>, JsError> {
        if value.is_undefined() {
            Ok(None)
        } else {
            Ok(Some(self.to_string(p, value)?))
        }
    }

    fn temporal_option_string(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<Option<String>, JsError> {
        let value = self.get_option_property(p, options, name)?;
        if value.is_undefined() {
            Ok(None)
        } else {
            self.to_string(p, value).map(Some)
        }
    }

    fn parse_fractional_second_digits(
        &mut self,
        p: &ResidualProgram,
        value: Option<&str>,
        is_number: bool,
    ) -> Result<Option<usize>, JsError> {
        let Some(value) = value else {
            return Ok(None);
        };
        if !is_number {
            if value == "auto" {
                return Ok(None);
            }
            return Err(self.range_error(p, "Invalid fractionalSecondDigits".into()));
        }
        let digits = value
            .parse::<f64>()
            .ok()
            .map(f64::floor)
            .filter(|digits| {
                digits.is_finite() && (0.0..=MAX_FRACTION_DIGITS as f64).contains(digits)
            })
            .ok_or_else(|| self.range_error(p, "Invalid fractionalSecondDigits".into()))?;
        Ok(Some(digits as usize))
    }
}

/// The fractional-second text of a ZonedDateTime string: the smallest unit's digits when one is
/// given, else the requested digit count, else the trimmed nanoseconds.
fn zoned_fraction_text(fractional: i32, options: &ZonedDateTimeStringOptions) -> String {
    if let Some(unit) = options.smallest_unit.as_deref() {
        match unit {
            "hour" | "minute" | "second" => String::new(),
            "millisecond" => format_fraction(fractional, FRACTIONAL_MILLISECOND_DIGITS),
            "microsecond" => format_fraction(fractional, FRACTIONAL_MICROSECOND_DIGITS),
            "nanosecond" => format_fraction(fractional, MAX_FRACTION_DIGITS),
            _ => String::new(),
        }
    } else if let Some(digits) = options.fractional_second_digits {
        format_fraction(fractional, digits)
    } else if fractional == 0 {
        String::new()
    } else {
        let digits = format!("{fractional:09}");
        format!(".{}", digits.trim_end_matches('0'))
    }
}

/// Whether the string options of a ZonedDateTime name allowed values.
fn zoned_string_options_are_valid(options: &ZonedDateTimeStringOptions) -> bool {
    CALENDAR_NAME_OPTIONS.contains(&options.calendar_name.as_str())
        && OFFSET_DISPLAY_OPTIONS.contains(&options.offset.as_str())
        && ROUNDING_MODES.contains(&options.rounding_mode.as_str())
        && options
            .smallest_unit
            .as_deref()
            .is_none_or(|unit| SMALLEST_UNITS.contains(&unit))
        && TIME_ZONE_NAME_OPTIONS.contains(&options.time_zone_name.as_str())
}
