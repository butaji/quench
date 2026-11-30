use super::*;

#[quench_macros::ext(IntlDatetimeNormalizeVm)]
impl Vm {
    /// Reads one option, validates it and returns the value to store, if any.
    fn normalize_date_time_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        allowed: &[&str],
        value: Value,
        flags: &mut OptionFlags,
    ) -> Result<Option<Value>, JsError> {
        match key {
            "localeMatcher" | "formatMatcher" | "hourCycle" | "weekday" | "era" | "year"
            | "month" | "day" | "dayPeriod" | "hour" | "minute" | "second" | "timeZoneName"
            | "dateStyle" | "timeStyle" => {
                self.normalize_text_option(p, key, allowed, value, flags)
            }
            "timeZone" => self.normalize_time_zone_option(p, value),
            "hour12" => Ok(Some(if self.truthy(value) {
                Value::TRUE
            } else {
                Value::FALSE
            })),
            "fractionalSecondDigits" => self.normalize_fractional_seconds(p, value).map(Some),
            "calendar" => self.normalize_calendar_option(p, key, value),
            "numberingSystem" => self.normalize_numbering_option(p, key, value),
            _ => Ok(None),
        }
    }

    /// A text option from a fixed list, which also marks the date or time components it sets.
    fn normalize_text_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        allowed: &[&str],
        value: Value,
        flags: &mut OptionFlags,
    ) -> Result<Option<Value>, JsError> {
        let text = self.to_string(p, value)?;
        if !allowed.contains(&text.as_str()) {
            return Err(self.range_error(p, format!("invalid {key}")));
        }
        match key {
            "year" | "month" | "day" | "weekday" | "era" | "dateStyle" => flags.has_date = true,
            "timeStyle" => flags.has_time = true,
            "hourCycle" | "localeMatcher" | "formatMatcher" | "timeZoneName" => {}
            _ => flags.has_time = true,
        }
        if matches!(key, "localeMatcher" | "formatMatcher") {
            Ok(None)
        } else {
            Ok(Some(self.allocate_string(text.into())))
        }
    }

    fn normalize_time_zone_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<Value>, JsError> {
        let zone = self.to_string(p, value)?;
        let Some(zone) = normalize_time_zone_identifier(&zone) else {
            return Err(self.range_error(p, "invalid timeZone".into()));
        };
        Ok(Some(self.allocate_string(zone.into())))
    }

    fn normalize_fractional_seconds(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let digits = self.to_number(p, value)?;
        if !digits.is_finite() || !(1.0..=DATE_TIME_MAX_FRACTIONAL_DIGITS).contains(&digits) {
            return Err(self.range_error(p, "invalid fractionalSecondDigits".into()));
        }
        Ok(Value::number(digits.floor()))
    }

    fn normalize_calendar_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
    ) -> Result<Option<Value>, JsError> {
        let text = self.to_string(p, value)?;
        if !quench_intl::valid_unicode_type(&text) {
            return Err(self.range_error(p, format!("invalid {key}")));
        }
        let calendar = quench_intl::calendar_alias(&text);
        Ok(quench_intl::valid_calendar(&calendar).then(|| self.allocate_string(calendar.into())))
    }

    fn normalize_numbering_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
    ) -> Result<Option<Value>, JsError> {
        let text = self.to_string(p, value)?.to_ascii_lowercase();
        if !quench_intl::valid_unicode_type(&text) {
            return Err(self.range_error(p, format!("invalid {key}")));
        }
        Ok(quench_intl::valid_numbering_system(&text).then(|| self.allocate_string(text.into())))
    }
}
