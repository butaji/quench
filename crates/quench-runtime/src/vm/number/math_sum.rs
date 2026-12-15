//! Math.hypot and Math.sumPrecise: the exact accumulation of a sum of doubles, with the non-finite cases of each.

use super::*;

/// Stored width of an f64 fraction field, and the mask of its exponent field.
const MANTISSA_BITS: u32 = 52;
const EXPONENT_MASK: u64 = 0x7ff;

impl Vm {
    pub(in crate::vm) fn math_hypot(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let numbers = args
            .iter()
            .copied()
            .map(|value| self.to_number(p, value))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Value::number(crate::staged::math::hypot(&numbers)))
    }

    pub(in crate::vm) fn math_sum_precise(
        &mut self,
        p: &ResidualProgram,
        iterable: Option<Value>,
    ) -> Result<Value, JsError> {
        let iterable = iterable.unwrap_or(Value::UNDEFINED);
        let iterator = self.get_iterator(p, iterable)?;
        let mut exact_sum = BigInt::from(0_u8);
        let mut state = PreciseSumState::default();
        loop {
            let step = match self.iterator_next(p, iterator) {
                Ok(step) => step,
                Err(error) => {
                    let _ = self.iterator_close(p, iterator);
                    return Err(error);
                }
            };
            let item = match self.iterator_result_value(p, step) {
                Ok(item) => item,
                Err(error) => {
                    let _ = self.iterator_close(p, iterator);
                    return Err(error);
                }
            };
            let Some(value) = item else {
                return Ok(Value::number(state.finish(exact_sum)));
            };
            let Some(number) = value.as_number() else {
                let error = self.expected_error(p, Expected::MathSumPreciseRequiresNumberValues);
                let _ = self.iterator_close(p, iterator);
                return Err(error);
            };
            state.add(number, &mut exact_sum);
        }
    }
}

#[derive(Default)]
struct PreciseSumState {
    infinity: Option<bool>,
    invalid: bool,
    positive_zero: bool,
    nonzero: bool,
}

impl PreciseSumState {
    fn add(&mut self, value: f64, sum: &mut BigInt) {
        if value.is_nan() {
            self.invalid = true;
        } else if value.is_infinite() {
            self.invalid |= self
                .infinity
                .is_some_and(|sign| sign != value.is_sign_positive());
            self.infinity
                .get_or_insert_with(|| value.is_sign_positive());
        } else if value == 0.0 {
            self.positive_zero |= value.is_sign_positive();
        } else {
            self.nonzero = true;
            let bits = value.to_bits();
            let fraction = bits & ((1_u64 << MANTISSA_BITS) - 1);
            let exponent = ((bits >> MANTISSA_BITS) & EXPONENT_MASK) as usize;
            let significand = if exponent == 0 {
                fraction
            } else {
                fraction | (1_u64 << MANTISSA_BITS)
            };
            let units = BigInt::from(significand) << exponent.saturating_sub(1);
            *sum += if value.is_sign_negative() {
                -units
            } else {
                units
            };
        }
    }

    fn finish(self, sum: BigInt) -> f64 {
        if self.invalid {
            f64::NAN
        } else if let Some(positive) = self.infinity {
            if positive {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            }
        } else if sum == BigInt::from(0_u8) {
            if !self.nonzero && !self.positive_zero {
                -0.0
            } else {
                0.0
            }
        } else {
            scaled_binary_sum(sum)
        }
    }
}

fn scaled_binary_sum(sum: BigInt) -> f64 {
    let negative = sum.sign() == Sign::Minus;
    let magnitude = if negative { -sum } else { sum };
    let bits = magnitude.magnitude().bits() as usize;
    let least = BINARY64.subnormal_exponent();
    let rounded = if bits < f64::MANTISSA_DIGITS as usize {
        magnitude.to_string().parse::<f64>().unwrap_or(f64::NAN) * power_of_two(least)
    } else {
        let shift = bits - f64::MANTISSA_DIGITS as usize;
        let mut significand = &magnitude >> shift;
        let remainder = &magnitude - (&significand << shift);
        let halfway = BigInt::from(1_u8) << (shift - 1);
        if remainder > halfway
            || remainder == halfway && (&significand & BigInt::from(1_u8)) != BigInt::from(0_u8)
        {
            significand += 1_u8;
        }
        significand.to_string().parse::<f64>().unwrap_or(f64::NAN)
            * power_of_two(shift as i32 + least)
    };
    if negative { -rounded } else { rounded }
}
