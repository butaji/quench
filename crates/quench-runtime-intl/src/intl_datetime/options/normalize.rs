use super::*;

use crate::option_read::parse_option_value;
use quench_intl::LocaleMatcher;
use quench_temporal::{OptionEnum, option_enum};

option_enum! {
    /// The `formatMatcher` option.
    enum FormatMatcher {
        Basic = ["basic"],
        BestFit = ["best fit"],
    }
}

option_enum! {
    /// The `hourCycle` option.
    enum HourCycleOption {
        H11 = ["h11"],
        H12 = ["h12"],
        H23 = ["h23"],
        H24 = ["h24"],
    }
}

option_enum! {
    /// The width of a weekday, era or day period.
    enum WidthOption {
        Narrow = ["narrow"],
        Short = ["short"],
        Long = ["long"],
    }
}

option_enum! {
    /// The style of a year, day, hour, minute or second.
    enum NumericOption {
        Numeric = ["numeric"],
        TwoDigit = ["2-digit"],
    }
}

option_enum! {
    /// The style of a month.
    enum MonthOption {
        Numeric = ["numeric"],
        TwoDigit = ["2-digit"],
        Narrow = ["narrow"],
        Short = ["short"],
        Long = ["long"],
    }
}

option_enum! {
    /// The `timeZoneName` option.
    enum TimeZoneNameOption {
        Short = ["short"],
        Long = ["long"],
        ShortOffset = ["shortOffset"],
        LongOffset = ["longOffset"],
        ShortGeneric = ["shortGeneric"],
        LongGeneric = ["longGeneric"],
    }
}

option_enum! {
    /// The `dateStyle` and `timeStyle` options.
    enum StyleOption {
        Full = ["full"],
        Long = ["long"],
        Medium = ["medium"],
        Short = ["short"],
    }
}

/// Parses a text option as the variant `T` names, marks the components it sets and returns the
/// canonical name as the value to store.
fn text_option<T: OptionEnum>(
    vm: &mut Vm,
    p: &ResidualProgram,
    key: &str,
    value: Value,
    flags: &mut OptionFlags,
) -> Result<Option<Value>, JsError> {
    let option = parse_option_value::<T>(vm, p, value, key)?;
    match key {
        "year" | "month" | "day" | "weekday" | "era" | "dateStyle" => flags.has_date = true,
        "timeStyle" => flags.has_time = true,
        "hourCycle" | "timeZoneName" => {}
        _ => flags.has_time = true,
    }
    Ok(Some(vm.allocate_string(option.name().into())))
}

#[quench_macros::ext(IntlDatetimeNormalizeVm)]
impl Vm {
    /// Reads one option, validates it and returns the value to store, if any.
    fn normalize_date_time_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        flags: &mut OptionFlags,
    ) -> Result<Option<Value>, JsError> {
        match key {
            "localeMatcher" => {
                parse_option_value::<LocaleMatcher>(self, p, value, key).map(|_| None)
            }
            "formatMatcher" => {
                parse_option_value::<FormatMatcher>(self, p, value, key).map(|_| None)
            }
            "hourCycle" => text_option::<HourCycleOption>(self, p, key, value, flags),
            "weekday" | "era" | "dayPeriod" => {
                text_option::<WidthOption>(self, p, key, value, flags)
            }
            "year" | "day" | "hour" | "minute" | "second" => {
                text_option::<NumericOption>(self, p, key, value, flags)
            }
            "month" => text_option::<MonthOption>(self, p, key, value, flags),
            "timeZoneName" => text_option::<TimeZoneNameOption>(self, p, key, value, flags),
            "dateStyle" | "timeStyle" => text_option::<StyleOption>(self, p, key, value, flags),
            _ => self.normalize_valued_option(p, key, value),
        }
    }

    /// Reads an option that normalizes to a value of its own: the zone, the hour-12 flag, the
    /// fractional digits, the calendar and the numbering system. Any other key stores nothing.
    fn normalize_valued_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
    ) -> Result<Option<Value>, JsError> {
        match key {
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
        Ok(quench_intl::calendar_id(&text)
            .map(|calendar| self.allocate_string(calendar.name().into())))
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
