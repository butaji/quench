//! Intrinsics of `math.fmod`, `math.modf` and `select`: the Lua values of their arguments, answered
//! by the shared arithmetic in `staged::math` and `staged::host_rows`.

use super::exact_int::float_to_exact_int64;
use super::wtf16::Units;
use super::*;

impl Vm {
    /// `math.fmod(a, b)` of two Lua numbers: exact when both are integers (a zero divisor is the
    /// host's error), else the binary64 remainder.
    pub(super) fn intrinsic_float_remainder(&mut self, args: &[Value]) -> Option<Value> {
        let [a, b] = *args else {
            return None;
        };
        let out = match (self.as_exact_int64(a), self.as_exact_int64(b)) {
            (Some(x), Some(y)) => {
                self.exact_int64(crate::staged::math::exact_remainder_truncated(x, y)?)
            }
            _ => {
                let x = self.exact_number_as_f64(a)?;
                let y = self.exact_number_as_f64(b)?;
                let rem = crate::staged::math::float_remainder_truncated(x, y);
                Value::from_float_bits64(rem.to_bits())
            }
        };
        self.reset_extra_returns_if_set();
        Some(out)
    }

    /// `math.modf(x)` of a Lua number: the integral part (an exact integer where it fits) and the
    /// fraction, as the call's two returns.
    pub(super) fn intrinsic_float_split(&mut self, args: &[Value]) -> Option<Value> {
        let v = *args.first()?;
        let values = if let Some(exact) = self.as_exact_int64(v) {
            [self.exact_int64(exact), Value::from_float_bits64(0.0_f64.to_bits())]
        } else {
            let (integral, fraction) = crate::staged::math::float_split(v.as_number()?);
            let whole = float_to_exact_int64(integral).map_or_else(
                || Value::from_float_bits64(integral.to_bits()),
                |exact| self.exact_int64(exact),
            );
            [whole, Value::from_float_bits64(fraction.to_bits())]
        };
        Some(self.set_return_values(&values))
    }

    /// `select('#', ...)`: the count of the arguments after the selector.
    pub(super) fn intrinsic_rest_count(&mut self, args: &[Value]) -> Option<Value> {
        let (&selector, rest) = args.split_first()?;
        if !self.is_count_selector(selector) {
            return None;
        }
        let count = i64::try_from(rest.len()).ok()?;
        self.reset_extra_returns_if_set();
        Some(self.exact_int64(count))
    }

    /// `select(n, ...)`: the arguments from `n` on. A `'#'` selector is the count.
    pub(super) fn intrinsic_rest_from(&mut self, args: &[Value]) -> Option<Value> {
        let (&selector, rest) = args.split_first()?;
        if self.is_count_selector(selector) {
            return self.intrinsic_rest_count(args);
        }
        let n = self.value_to_integer(selector)?;
        let start = crate::staged::host_rows::rest_window_start(n, rest.len())?;
        Some(self.set_return_values(&rest[start..]))
    }

    pub(super) fn is_count_selector(&self, selector: Value) -> bool {
        self.heap
            .flat_text(selector)
            .is_some_and(|text| matches!(text.units(), Units::Ascii(bytes) if bytes == b"#"))
    }
}
