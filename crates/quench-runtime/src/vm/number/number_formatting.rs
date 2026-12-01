//! Number builtins: number formatting.

use super::*;

const FIXED_NOTATION_MIN_EXPONENT: i32 = -6;

impl Vm {
    pub(in crate::vm) fn number_receiver_value(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<f64, JsError> {
        if let Some(number) = receiver.as_number() {
            return Ok(number);
        }
        self.boxed_primitive_value(receiver)
            .and_then(Value::as_number)
            .ok_or_else(|| {
                self.type_error(p, "Number method called on incompatible receiver".into())
            })
    }

    pub(in crate::vm) fn number_format(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
        kind: Native,
    ) -> Result<Value, JsError> {
        let number = self.number_receiver_value(p, receiver)?;
        let number = if number == 0.0 { 0.0 } else { number };
        let digits_value = args.first().copied().filter(|value| !value.is_undefined());
        if !number.is_finite() {
            return self.number_format_nonfinite(p, number, digits_value, kind);
        }
        let digits = digits_value
            .map(|value| self.number_format_digits(p, value))
            .transpose()?;
        let text = match kind {
            Native::NumberFixed if number.abs() < FIXED_EXPONENTIAL_FROM => {
                return Ok(with_fixed_text(number, digits.unwrap_or(0), |text| {
                    self.heap.alloc_ascii_run(text)
                }));
            }
            Native::NumberFixed => number_to_decimal(number),
            Native::NumberPrecision => self.number_precision_text(p, number, digits)?,
            _ => unreachable!(),
        };
        Ok(self.heap.alloc_string(text.into()))
    }

    /// `toFixed` and `toPrecision` of a non-finite number: the digits argument is still converted.
    fn number_format_nonfinite(
        &mut self,
        p: &ResidualProgram,
        number: f64,
        digits_value: Option<Value>,
        kind: Native,
    ) -> Result<Value, JsError> {
        if let Some(value) = digits_value {
            if kind == Native::NumberFixed {
                let _ = self.number_format_digits(p, value)?;
            } else {
                let _ = self.to_number(p, value)?;
            }
        }
        Ok(self.heap.alloc_string(number_to_decimal(number).into()))
    }

    /// The text of `toPrecision` for a finite number with its digits argument, if given.
    fn number_precision_text(
        &mut self,
        p: &ResidualProgram,
        number: f64,
        digits: Option<usize>,
    ) -> Result<String, JsError> {
        match digits {
            None => Ok(number_to_decimal(number)),
            Some(0) => Err(self.range_error(p, "Invalid precision".into())),
            Some(digits) => Ok(precision_text(number, digits)),
        }
    }

    pub(super) fn number_format_digits(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<usize, JsError> {
        let value = self.to_number(p, value)?;
        if value.is_nan() {
            return Ok(0);
        }
        if !value.is_finite() || !(0.0..=MAX_NUMBER_FORMAT_DIGITS as f64).contains(&value.trunc()) {
            return Err(self.range_error(p, "Invalid precision".into()));
        }
        Ok(value.trunc() as usize)
    }

    pub(in crate::vm) fn number_exponential(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let number = self.number_receiver_value(p, receiver)?;
        let number = if number == 0.0 { 0.0 } else { number };
        let digits = self.exponential_digits(p, number, args.first().copied())?;
        let text = exponential_text(number, digits);
        Ok(self.heap.alloc_string(text.into()))
    }

    /// The digits argument of `toExponential`: `None` when it is absent or undefined.
    fn exponential_digits(
        &mut self,
        p: &ResidualProgram,
        number: f64,
        argument: Option<Value>,
    ) -> Result<Option<usize>, JsError> {
        match argument {
            None | Some(Value::UNDEFINED) => Ok(None),
            Some(value) => {
                let value = self.to_number(p, value)?;
                let digits = if value.is_nan() || value == 0.0 || !number.is_finite() {
                    0
                } else if !value.is_finite() || value.trunc() < 0.0 {
                    return Err(self.range_error(p, "toExponential() argument out of range".into()));
                } else {
                    value.trunc() as usize
                };
                if number.is_finite() && digits > MAX_NUMBER_FORMAT_DIGITS {
                    return Err(self.range_error(p, "toExponential() argument out of range".into()));
                }
                Ok(Some(digits))
            }
        }
    }
}

/// The text of `toPrecision` for a finite number at `digits` significant digits.
fn precision_text(number: f64, digits: usize) -> String {
    let magnitude = if number == 0.0 {
        0
    } else {
        number.abs().log10().floor() as i32
    };
    if magnitude >= digits as i32 || magnitude < FIXED_NOTATION_MIN_EXPONENT {
        format_scientific(number, digits - 1)
    } else {
        format!(
            "{number:.precision$}",
            precision = (digits as i32 - magnitude - 1) as usize
        )
    }
}

/// The text of `toExponential`, with `digits` fraction digits when given.
fn exponential_text(number: f64, digits: Option<usize>) -> String {
    if number.is_nan() {
        "NaN".to_owned()
    } else if number.is_infinite() {
        if number.is_sign_negative() {
            "-Infinity".to_owned()
        } else {
            "Infinity".to_owned()
        }
    } else {
        match digits {
            Some(digits) => format_scientific_exponential(number, digits),
            None => normalize_exponent_sign(&format!("{number:e}")),
        }
    }
}
