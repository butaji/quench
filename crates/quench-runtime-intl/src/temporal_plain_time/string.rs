use super::*;
use crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES;
use crate::temporal_difference_options::get_option;
use quench_temporal::{OptionEnum, RoundingMode, StringUnit};

/// The options `toString` reads, validated.
struct ToStringOptions {
    fractional_digits: Option<usize>,
    smallest_unit: Option<StringUnit>,
    rounding_mode: RoundingMode,
}

#[quench_macros::ext(TemporalPlainTimeStringVm)]
impl Vm {
    pub(super) fn temporal_plain_time_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        options: Value,
    ) -> Result<Value, JsError> {
        let ToStringOptions {
            fractional_digits,
            smallest_unit,
            rounding_mode,
        } = self.read_to_string_options(p, options)?;
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let (quantum, precision, omit_seconds) =
            to_string_precision(fractional_digits, smallest_unit);
        let rounded = (quench_temporal::round_temporal_nanoseconds(
            time_of_day_nanos(time),
            quantum,
            rounding_mode,
        ) * quantum)
            .rem_euclid(NANOS_PER_DAY);
        let clock = clock_text(rounded, omit_seconds);
        let fraction = fraction_text(
            rounded % TIME_UNIT_NANOSECOND_SCALES[SECOND_UNIT],
            precision,
            omit_seconds,
        );
        Ok(self.allocate_string(format!("{clock}{fraction}").into()))
    }

    fn read_to_string_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<ToStringOptions, JsError> {
        let mut fractional_digits = None;
        let mut smallest_unit = None;
        let mut rounding_mode = RoundingMode::Trunc;
        if !options.is_undefined() {
            if !self.is_object_like(options) {
                return Err(self.type_error(p, "Invalid string options".into()));
            }
            let fractional_atom = self.intern_atom("fractionalSecondDigits");
            let fractional_value = self.get_property(p, options, fractional_atom)?;
            if !fractional_value.is_undefined() {
                fractional_digits = self.read_fractional_second_digits(p, fractional_value)?;
            }
            if let Some(mode) = get_option(self, p, options, "roundingMode")? {
                rounding_mode = mode;
            }
            let smallest_atom = self.intern_atom("smallestUnit");
            let smallest_value = self.get_property(p, options, smallest_atom)?;
            if !smallest_value.is_undefined() {
                smallest_unit = Some(self.read_smallest_unit(p, smallest_value)?);
            }
        }
        Ok(ToStringOptions {
            fractional_digits,
            smallest_unit,
            rounding_mode,
        })
    }

    /// `fractionalSecondDigits`: a digit count, or `None` for `"auto"`.
    fn read_fractional_second_digits(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<usize>, JsError> {
        if value.as_number().is_some() {
            let number = self.to_number(p, value)?.floor();
            if !(0.0..=PLAIN_TIME_FRACTIONAL_SECOND_DIGITS as f64).contains(&number) {
                return Err(self.range_error(p, "Invalid fractionalSecondDigits".into()));
            }
            return Ok(Some(number as usize));
        }
        let text = self.to_string(p, value)?;
        if text != "auto" {
            return Err(self.range_error(p, "Invalid fractionalSecondDigits".into()));
        }
        Ok(None)
    }

    /// `smallestUnit` for `toString`: one of the allowed units, without a plural `s`.
    fn read_smallest_unit(&mut self, p: &ResidualProgram, value: Value) -> Result<StringUnit, JsError> {
        let unit = self.to_string(p, value)?;
        StringUnit::from_spelling(&unit)
            .ok_or_else(|| self.range_error(p, "Invalid smallestUnit".into()))
    }
}

/// The rounding quantum, the fractional digits it shows, and whether seconds are omitted.
fn to_string_precision(
    fractional_digits: Option<usize>,
    smallest_unit: Option<StringUnit>,
) -> (i128, Option<usize>, bool) {
    if let Some(unit) = smallest_unit {
        return (
            unit.nanoseconds(),
            Some(unit.fraction_digits()),
            unit == StringUnit::Minute,
        );
    }
    if let Some(digits) = fractional_digits {
        let quantum = DECIMAL_BASE.pow((PLAIN_TIME_FRACTIONAL_SECOND_DIGITS - digits) as u32);
        return (quantum, Some(digits), false);
    }
    (1, None, false)
}

/// The `HH:MM` or `HH:MM:SS` text of a time of day in nanoseconds.
fn clock_text(rounded: i128, omit_seconds: bool) -> String {
    let hour = rounded / TIME_UNIT_NANOSECOND_SCALES[HOUR_UNIT];
    let minute = rounded / TIME_UNIT_NANOSECOND_SCALES[MINUTE_UNIT] % MINUTES_PER_HOUR;
    let second = rounded / TIME_UNIT_NANOSECOND_SCALES[SECOND_UNIT] % SECONDS_PER_MINUTE;
    if omit_seconds {
        format!(
            "{hour:0width$}:{minute:0width$}",
            width = PLAIN_TIME_TIME_COMPONENT_WIDTH,
        )
    } else {
        format!(
            "{hour:0width$}:{minute:0width$}:{second:0width$}",
            width = PLAIN_TIME_TIME_COMPONENT_WIDTH,
        )
    }
}

/// The `.fff` text of a time's sub-second part: `precision` digits when given, else the
/// digits without trailing zeros.
fn fraction_text(fractional: i128, precision: Option<usize>, omit_seconds: bool) -> String {
    if omit_seconds {
        return String::new();
    }
    let digits_text = format!(
        "{fractional:0width$}",
        width = PLAIN_TIME_FRACTIONAL_SECOND_DIGITS,
    );
    match precision {
        Some(0) => String::new(),
        Some(digits) => format!(".{}", &digits_text[..digits]),
        None if fractional == 0 => String::new(),
        None => {
            let trimmed = digits_text.trim_end_matches('0');
            if trimmed.is_empty() {
                String::new()
            } else {
                format!(".{trimmed}")
            }
        }
    }
}
