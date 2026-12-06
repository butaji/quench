//! The `Number` natives (`parseFloat`, locale and radix formatting) and the `Math` functions.
use super::super::{layer_hooks, number, string_extra, wtf16};
use super::*;
use crate::units::DECIMAL_RADIX;

/// The radixes `Number.prototype.toString` accepts.
const RADIX_RANGE: std::ops::RangeInclusive<u32> = 2..=36;
/// The xorshift64 shifts of the `Math.random` step: left 13, right 7, then left 17.
const XORSHIFT64_LEFT_FIRST: u32 = 13;
/// The right shift of the `Math.random` xorshift64 step.
const XORSHIFT64_RIGHT: u32 = 7;
/// The final left shift of the `Math.random` xorshift64 step.
const XORSHIFT64_LEFT_LAST: u32 = 17;
/// The bits of a `Math.random` draw: the 53 of a double's significand.
const RANDOM_MANTISSA_BITS: u32 = 53;

impl Vm {
    /// Runs the `Number` native `native` on the receiver `this` and the call's arguments.
    pub(super) fn number_text_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::NumberParseFloat => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                if let Some(string) = self.core.heap.string(value) {
                    return Ok(Value::number(string.read_units(number::parse_float_units)));
                }
                let text = self.to_string(p, value)?;
                Ok(Value::number(number::parse_float(&text)))
            }
            Native::NumberToLocaleString => {
                let number = self.number_receiver_value(p, this)?;
                layer_hooks::intl_format_primitive(self, p, Value::number(number), args)
            }
            Native::NumberString => self.number_string_native(p, this, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// `Number.prototype.toString` at the radix of the first argument (ten when absent).
    fn number_string_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let number = self.number_receiver_value(p, this)?;
        let radix = match args.first().copied() {
            Some(value) if !value.is_undefined() => self.to_number(p, value)? as u32,
            _ => DECIMAL_RADIX,
        };
        if !RADIX_RANGE.contains(&radix) {
            return Err(self.range_error(p, "Invalid radix".into()));
        }
        if radix == DECIMAL_RADIX || !number.is_finite() {
            return Ok(self
                .core
                .heap
                .alloc_string(wtf16::JsString::from_number(number)));
        }
        Ok(self
            .heap
            .alloc_string(string_extra::number_to_radix_string(number, radix)))
    }

    /// Runs the `Math` native `native` on the call's arguments.
    pub(super) fn math_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::MathAtan2 | Native::MathImul => self.math_pair_native(p, native, args),
            Native::MathMin | Native::MathMax => self.math_extremum(p, native, args),
            Native::MathHypot => self.math_hypot(p, args),
            Native::MathSumPrecise => self.math_sum_precise(p, args.first().copied()),
            Native::MathRandom => Ok(self.math_random()),
            native if number::is_math_unary(native) => self.math_unary_native(p, native, args),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    /// `Math.atan2` and `Math.imul` of the first two arguments, as numbers.
    fn math_pair_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let first = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let second = self.to_number(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let result = if native == Native::MathAtan2 {
            number::math_numbers(native, &[first, second]).expect("Math.atan2")
        } else {
            number::math_numbers(native, &[first, second]).expect("Math.imul")
        };
        Ok(Value::number(result))
    }

    /// `Math.min` and `Math.max` of all the arguments, as numbers.
    fn math_extremum(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut numbers = smallvec::SmallVec::<[f64; number::MATH_INLINE_ARGUMENTS]>::new();
        for value in args {
            numbers.push(self.to_number(p, *value)?);
        }
        Ok(Value::number(
            number::math_numbers(native, &numbers).expect("Math.min or Math.max"),
        ))
    }

    /// A one-argument `Math` function of the first argument, as a number.
    fn math_unary_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        Ok(Value::number(
            number::math_unary(native, value).expect("a unary Math native"),
        ))
    }

    /// `Math.random`: one xorshift64 step of the VM's state, its top 53 bits over 2^53.
    fn math_random(&mut self) -> Value {
        crate::clock::note_input("Math.random");
        let mut state = self.core.random_state;
        state ^= state << XORSHIFT64_LEFT_FIRST;
        state ^= state >> XORSHIFT64_RIGHT;
        state ^= state << XORSHIFT64_LEFT_LAST;
        self.core.random_state = state;
        Value::number(
            (state >> (u64::BITS - RANDOM_MANTISSA_BITS)) as f64
                / (1u64 << RANDOM_MANTISSA_BITS) as f64,
        )
    }
}
