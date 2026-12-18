//! The `Number` natives (`parseFloat`, locale and radix formatting) and the `Math` functions.
use super::super::{layer_hooks, number, string_extra, wtf16};
use super::*;
use crate::units::DECIMAL_RADIX;
use std::num::NonZeroU64;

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
                if let Some(units) = self.heap.string_units(value) {
                    return Ok(Value::number(number::parse_float_units(units)));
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
            return Ok(self.heap.alloc_string(wtf16::JsString::from_number(number)));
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
        let state = next_random_state(
            &mut self.native.random_state,
            crate::clock::random_nonzero_seed,
        );
        Value::number(
            (state >> (u64::BITS - RANDOM_MANTISSA_BITS)) as f64
                / (1u64 << RANDOM_MANTISSA_BITS) as f64,
        )
    }
}

/// Advance the nonzero xorshift state, initializing it only when `Math.random` is first used.
fn next_random_state(state: &mut Option<NonZeroU64>, seed: impl FnOnce() -> NonZeroU64) -> u64 {
    let mut next = state.get_or_insert_with(seed).get();
    next ^= next << XORSHIFT64_LEFT_FIRST;
    next ^= next >> XORSHIFT64_RIGHT;
    next ^= next << XORSHIFT64_LEFT_LAST;
    *state = Some(NonZeroU64::new(next).expect("xorshift preserves nonzero state"));
    next
}

#[cfg(test)]
mod random_tests {
    use super::*;

    #[test]
    fn random_state_is_seeded_once_on_first_draw() {
        let mut state = None;
        let mut seed_calls = 0;
        let first = next_random_state(&mut state, || {
            seed_calls += 1;
            NonZeroU64::new(0x9E37_79B9_7F4A_7C15).unwrap()
        });
        let second = next_random_state(&mut state, || {
            seed_calls += 1;
            unreachable!("an initialized sequence must not reseed")
        });
        assert_eq!(seed_calls, 1);
        assert_eq!(first, 0xDC1B_77AE_0BF3_4DAD);
        assert_eq!(second, 0x64F0_EEB9_026E_6076);
        assert!(state.is_some_and(|state| state.get() != 0));
    }

    #[test]
    fn resetting_a_realm_restarts_the_virtual_sequence_lazily() {
        let mut state = None;
        let seed = || NonZeroU64::new(0x9E37_79B9_7F4A_7C15).unwrap();
        let first = next_random_state(&mut state, seed);
        assert!(state.is_some());
        state = None;
        assert!(state.is_none());
        assert_eq!(next_random_state(&mut state, seed), first);
    }
}
