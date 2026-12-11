use super::*;

#[quench_macros::ext(TemporalDurationFormatVm)]
impl Vm {
    pub(super) fn temporal_duration_to_string(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        args: &[Value],
    ) -> Result<String, JsError> {
        let options = args.first().copied().unwrap_or(Value::UNDEFINED);
        if options.is_undefined() {
            return Ok(format_duration(fields));
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Options must be an object".into()));
        }
        let fractional_atom = self.intern_atom("fractionalSecondDigits");
        let fractional = self.get_property(p, options, fractional_atom)?;
        let digits = self.duration_fractional_digits(p, fractional)?;
        let rounding_atom = self.intern_atom("roundingMode");
        let rounding = self.get_property(p, options, rounding_atom)?;
        let rounding_mode = self.duration_rounding_mode(p, rounding, "trunc")?;
        let smallest_atom = self.intern_atom("smallestUnit");
        let smallest = self.get_property(p, options, smallest_atom)?;
        let digits = self.duration_smallest_unit_digits(p, smallest)?.or(digits);
        let rounded = round_duration_for_string(fields, digits, &rounding_mode);
        self.validate_duration_fields(p, &rounded)?;
        Ok(format_duration_with_digits(&rounded, digits))
    }

    pub(super) fn duration_fractional_digits(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<usize>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        if value.as_number().is_some() {
            let number = self.to_number(p, value)?.floor();
            if !number.is_finite() || !(0.0..=MAX_FRACTIONAL_SECOND_DIGITS as f64).contains(&number)
            {
                return Err(self.range_error(p, "Invalid fractionalSecondDigits".into()));
            }
            return Ok(Some(number as usize));
        }
        let text = self.to_string(p, value)?;
        if text == "auto" {
            Ok(None)
        } else {
            Err(self.range_error(p, "Invalid fractionalSecondDigits".into()))
        }
    }

    pub(super) fn duration_rounding_mode(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        default: &str,
    ) -> Result<String, JsError> {
        if value.is_undefined() {
            return Ok(default.to_owned());
        }
        let mode = self.to_string(p, value)?;
        if DURATION_ROUNDING_MODE_NAMES.contains(&mode.as_str()) {
            Ok(mode)
        } else {
            Err(self.range_error(p, "Invalid roundingMode".into()))
        }
    }

    pub(super) fn duration_smallest_unit_digits(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<usize>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        let unit = self.to_string(p, value)?;
        let digits = match unit.as_str() {
            "second" | "seconds" => 0,
            "millisecond" | "milliseconds" => MILLISECOND_FRACTION_DIGITS,
            "microsecond" | "microseconds" => MICROSECOND_FRACTION_DIGITS,
            "nanosecond" | "nanoseconds" => NANOSECOND_FRACTION_DIGITS,
            _ => return Err(self.range_error(p, "Invalid smallestUnit".into())),
        };
        Ok(Some(digits))
    }
}

const DATE_UNIT_SUFFIXES: [(usize, &str); 4] = [
    (DURATION_YEARS_FIELD, "Y"),
    (DURATION_MONTHS_FIELD, "M"),
    (DURATION_WEEKS_FIELD, "W"),
    (DURATION_DAYS_FIELD, "D"),
];
const TIME_UNIT_SUFFIXES: [(usize, &str); 2] =
    [(DURATION_HOURS_FIELD, "H"), (DURATION_MINUTES_FIELD, "M")];
const MILLISECOND_FRACTION_DIGITS: usize = 3;
const MICROSECOND_FRACTION_DIGITS: usize = 6;
const NANOSECOND_FRACTION_DIGITS: usize = MAX_FRACTIONAL_SECOND_DIGITS;
const FRACTION_DIGIT_TOP_UNITS: [(usize, usize); 3] = [
    (0, DURATION_SECONDS_FIELD),
    (3, DURATION_MILLISECONDS_FIELD),
    (6, DURATION_MICROSECONDS_FIELD),
];

pub(super) fn format_duration(fields: &[f64; TEMPORAL_DURATION_FIELDS]) -> String {
    format_duration_with_digits(fields, None)
}

pub(super) fn format_duration_with_digits(
    fields: &[f64; TEMPORAL_DURATION_FIELDS],
    fractional_digits: Option<usize>,
) -> String {
    let sign = fields
        .iter()
        .find(|value| **value != 0.0)
        .map_or(1.0, |value| value.signum());
    let values = fields.map(|value| value.abs());
    let mut result = if sign < 0.0 {
        "-P".to_owned()
    } else {
        "P".to_owned()
    };
    for (index, suffix) in DATE_UNIT_SUFFIXES {
        if values[index] != 0.0 {
            result.push_str(&format_number(values[index]));
            result.push_str(suffix);
        }
    }
    let time = values[DURATION_HOURS_FIELD..]
        .iter()
        .any(|value| *value != 0.0)
        || fractional_digits.is_some();
    if time {
        result.push('T');
        push_time_units(&mut result, fields, fractional_digits);
    }
    if result == "P" || result == "-P" {
        format!("{result}T0S")
    } else {
        result
    }
}

fn push_time_units(
    result: &mut String,
    fields: &[f64; TEMPORAL_DURATION_FIELDS],
    fractional_digits: Option<usize>,
) {
    for (index, suffix) in TIME_UNIT_SUFFIXES {
        if fields[index] != 0.0 {
            result.push_str(&format_number(fields[index].abs()));
            result.push_str(suffix);
        }
    }
    let scales = &DURATION_TIME_NANOSECOND_SCALES[DURATION_SECONDS_FIELD - DURATION_DAYS_FIELD..];
    let nanos = fields[DURATION_SECONDS_FIELD..]
        .iter()
        .zip(scales.iter().copied())
        .map(|(value, scale)| (*value as i128).abs() * scale)
        .sum::<i128>();
    if nanos == 0 && fields[DURATION_SECONDS_FIELD] == 0.0 && fractional_digits.is_none() {
        return;
    }
    let seconds = nanos / NANOSECONDS_PER_SECOND;
    let fraction = nanos % NANOSECONDS_PER_SECOND;
    result.push_str(&seconds.to_string());
    if fraction != 0 || fractional_digits.is_some_and(|digits| digits > 0) {
        let fraction = format!("{fraction:09}");
        let fraction = if let Some(digits) = fractional_digits {
            fraction[..digits].to_owned()
        } else {
            fraction.trim_end_matches('0').to_owned()
        };
        result.push('.');
        result.push_str(&fraction);
    }
    result.push('S');
}

pub(super) fn round_duration_for_string(
    fields: &[f64; TEMPORAL_DURATION_FIELDS],
    digits: Option<usize>,
    rounding_mode: &str,
) -> [f64; TEMPORAL_DURATION_FIELDS] {
    let Some(digits) = digits else {
        return *fields;
    };
    let total = fields[DURATION_HOURS_FIELD..]
        .iter()
        .zip(
            DURATION_TIME_NANOSECOND_SCALES[DURATION_HOURS_FIELD - DURATION_DAYS_FIELD..]
                .iter()
                .copied(),
        )
        .map(|(value, scale)| *value as i128 * scale)
        .sum::<i128>();
    let quantum = DECIMAL_RADIX.pow((MAX_FRACTIONAL_SECOND_DIGITS - digits) as u32);
    let rounded = round_duration_integer(total, quantum, rounding_mode) * quantum;
    let top = round_top_field(fields, digits);
    let mut result = *fields;
    result[DURATION_HOURS_FIELD..].fill(0.0);
    fill_time_fields(&mut result, top, rounded);
    result.iter_mut().for_each(|value| {
        if *value == 0.0 {
            *value = 0.0;
        }
    });
    result
}

/// The largest unit a string keeps: the original top unit, capped by the requested precision.
fn round_top_field(fields: &[f64; TEMPORAL_DURATION_FIELDS], digits: usize) -> usize {
    if fields[DURATION_DAYS_FIELD] != 0.0 {
        return DURATION_DAYS_FIELD;
    }
    let original_top = (DURATION_HOURS_FIELD..=DURATION_NANOSECONDS_FIELD)
        .find(|index| fields[*index] != 0.0)
        .unwrap_or(DURATION_SECONDS_FIELD);
    let requested_top = FRACTION_DIGIT_TOP_UNITS
        .iter()
        .find(|(max_digits, _)| digits <= *max_digits)
        .map_or(DURATION_NANOSECONDS_FIELD, |(_, unit)| *unit);
    original_top.min(requested_top)
}

/// Writes the nanoseconds `nanos` into the time fields from `top` down, keeping the sign.
fn fill_time_fields(result: &mut [f64; TEMPORAL_DURATION_FIELDS], top: usize, nanos: i128) {
    let sign = nanos.signum();
    let mut remainder = nanos.unsigned_abs();
    if top == DURATION_DAYS_FIELD {
        let day_scale = DURATION_TIME_NANOSECOND_SCALES[0] as u128;
        result[DURATION_DAYS_FIELD] += sign as f64 * (remainder / day_scale) as f64;
        remainder %= day_scale;
    }
    for index in top.max(DURATION_HOURS_FIELD)..TEMPORAL_DURATION_FIELDS {
        let scale = DURATION_TIME_NANOSECOND_SCALES[index - DURATION_DAYS_FIELD] as u128;
        result[index] = sign as f64 * (remainder / scale) as f64;
        remainder %= scale;
    }
}

pub(super) fn format_number(number: f64) -> String {
    if number.fract() == 0.0 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}
