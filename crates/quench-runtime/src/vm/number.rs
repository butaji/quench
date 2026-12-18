use super::native_rows::Holder;
use super::property_key::PropertyKey;
use super::*;
use crate::staged::call_native::{MathCall, concrete_math_call};
use crate::staged::math::{FloatUnary, ROUND_HALF, float_extreme};
use num_bigint::{BigInt, Sign};
use smallvec::SmallVec;

const BINARY_MATH_ARGUMENTS: usize = 2;

const MINIMUM_SUBNORMAL_BIT_PATTERN: u64 = 1;
const MINIMUM_POSITIVE_SUBNORMAL: f64 = f64::from_bits(MINIMUM_SUBNORMAL_BIT_PATTERN);
const NUMBER_RADIX_PREFIX_LENGTH: usize = 2;
use super::number_parse::{
    INFINITY_LITERAL, decimal_value, radix_digit_run, radix_digits_value, scan_decimal, split_sign,
    trim_ascii_space, trim_leading_space, with_ascii_units,
};
use super::wtf16::Units;
use crate::float_layout::{BINARY64, power_of_two};
use crate::units::{BINARY_RADIX, DECIMAL_RADIX, HEXADECIMAL_RADIX, OCTAL_RADIX};

mod installation;
mod math_sum;
mod number_formatting;
const MAX_NUMBER_FORMAT_DIGITS: usize = 100;

/// StringToNumber of wide or ASCII `units` (the ToNumber of a string), read in place.
pub(super) fn string_to_number_units(units: Units<'_>) -> f64 {
    with_ascii_units(units, string_to_number_bytes)
}

/// StringToNumber of ASCII `bytes`: the text with its whitespace trimmed, as a
/// StringNumericLiteral. Empty text is 0; `0x`, `0o` and `0b` take no sign; Infinity takes one.
pub(crate) fn string_to_number_bytes(bytes: &[u8]) -> f64 {
    let text = trim_ascii_space(bytes);
    if text.is_empty() {
        return 0.0;
    }
    if let Some(radix) = radix_prefix(text) {
        return radix_literal_value(&text[NUMBER_RADIX_PREFIX_LENGTH..], radix);
    }
    match text {
        b"Infinity" | b"+Infinity" => return f64::INFINITY,
        b"-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    match scan_decimal(text) {
        Some(decimal) if decimal.len == text.len() => decimal_value(&decimal),
        _ => f64::NAN,
    }
}

/// StringToNumber for host-owned UTF-8 text, through the same UTF-16 path as VM strings.
pub(crate) fn string_to_number_text(text: &str) -> f64 {
    if text.is_ascii() {
        return string_to_number_bytes(text.as_bytes());
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    string_to_number_units(Units::Wide(&units))
}

/// The radix a `0b`, `0o` or `0x` prefix (either case) selects, `None` for other text.
fn radix_prefix(text: &[u8]) -> Option<u32> {
    match text.get(..NUMBER_RADIX_PREFIX_LENGTH)? {
        b"0b" | b"0B" => Some(BINARY_RADIX),
        b"0o" | b"0O" => Some(OCTAL_RADIX),
        b"0x" | b"0X" => Some(HEXADECIMAL_RADIX),
        _ => None,
    }
}

/// The value of the digits after a radix prefix: NaN when there are none or one is invalid.
fn radix_literal_value(digits: &[u8], radix: u32) -> f64 {
    if digits.is_empty() || radix_digit_run(digits, radix) != digits.len() {
        f64::NAN
    } else {
        radix_digits_value(digits, radix)
    }
}

/// parseFloat of `text`: the longest StrDecimalLiteral prefix after its leading whitespace.
pub(super) fn parse_float(text: &str) -> f64 {
    let text = text.trim_start_matches(crate::staged::is_ecma_whitespace_char);
    parse_float_bytes(text.as_bytes())
}

/// parseFloat of wide or ASCII `units`, read in place.
pub(super) fn parse_float_units(units: Units<'_>) -> f64 {
    with_ascii_units(units, parse_float_bytes)
}

/// parseFloat of ASCII `bytes`: the longest StrDecimalLiteral prefix after leading whitespace,
/// or an Infinity literal, with its sign.
pub(super) fn parse_float_bytes(bytes: &[u8]) -> f64 {
    let text = trim_leading_space(bytes);
    let (negative, unsigned) = split_sign(text);
    if unsigned.starts_with(INFINITY_LITERAL) {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    scan_decimal(text).map_or(f64::NAN, |decimal| decimal_value(&decimal))
}

impl Vm {
    pub(super) fn call_number_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        Ok(match native {
            Native::Number => {
                let value = args.first().copied().unwrap_or_else(|| Value::number(0.0));
                let primitive = if self.is_object_like(value) {
                    self.to_primitive(p, value, "number")?
                } else {
                    value
                };
                let number = match self.heap.get(primitive) {
                    Some(Cell::BigInt(value)) => value.to_f64(),
                    _ => self.to_number(p, primitive)?,
                };
                Value::number(number)
            }
            Native::NumberIsNaN
            | Native::NumberIsFinite
            | Native::NumberIsInteger
            | Native::NumberIsSafeInteger => {
                Value::boolean(number_predicate(native, value).unwrap_or_default())
            }
            _ => return Err(JsError("invalid Number native".into())),
        })
    }
}

/// What the global `isNaN` or `isFinite` returns for the Number its argument converted to;
/// `None` for any other native.
pub fn global_number_predicate(native: Native, number: f64) -> Option<bool> {
    Some(match native {
        Native::GlobalIsNaN => number.is_nan(),
        Native::GlobalIsFinite => number.is_finite(),
        _ => return None,
    })
}

/// What `Number.isNaN`, `isFinite`, `isInteger` or `isSafeInteger` returns for `value`: none
/// coerces its argument, so a non-Number answers `false`. `None` for any other native.
pub fn number_predicate(native: Native, value: Value) -> Option<bool> {
    use crate::staged::call_native::NumberNative;
    let row = match native {
        Native::NumberIsNaN => NumberNative::IsNaN,
        Native::NumberIsFinite => NumberNative::IsFinite,
        Native::NumberIsInteger => NumberNative::IsInteger,
        Native::NumberIsSafeInteger => NumberNative::IsSafeInteger,
        _ => return None,
    };
    Some(crate::staged::builtins::concrete_number_predicate(
        row, value,
    ))
}

/// The coefficient text and exponent of a `{:e}` formatted number.
fn scientific_parts(value: &str) -> (&str, i32) {
    let (coefficient, exponent) = value.split_once('e').unwrap_or((value, "0"));
    (coefficient, exponent.parse::<i32>().unwrap_or_default())
}

pub(super) fn number_to_decimal(number: f64) -> String {
    crate::number_to_string::format(number)
}

fn format_scientific_exponential(number: f64, digits: usize) -> String {
    let radix = f64::from(DECIMAL_RADIX);
    let value = format!("{number:.digits$e}");
    let (coefficient, exponent) = scientific_parts(&value);
    let scaled = number.abs() / radix.powi(exponent - digits as i32);
    if scaled.fract() == ROUND_HALF {
        let mut rounded = scaled.floor() + 1.0;
        let mut exponent = exponent;
        if rounded == radix.powi(digits as i32 + 1) {
            rounded /= radix;
            exponent += 1;
        }
        let coefficient = rounded / radix.powi(digits as i32);
        let sign = if number.is_sign_negative() { "-" } else { "" };
        return format!("{sign}{coefficient:.digits$}e{exponent:+}");
    }
    format!("{coefficient}e{exponent:+}")
}

fn normalize_exponent_sign(text: &str) -> String {
    let Some((mantissa, exponent)) = text.split_once('e') else {
        return text.to_owned();
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return text.to_owned();
    };
    format!("{mantissa}e{exponent:+}")
}

/// Arguments a Math call of Numbers keeps inline (`math_numbers`); longer calls allocate.
pub const MATH_INLINE_ARGUMENTS: usize = 4;

/// The Math function `native` computes on Numbers, the one table every tier reads: each tier derives
/// its dispatch from `MathCall`, and each body is written once, in `staged::math` or in the libm it
/// names. `None` for any other native.
pub const fn math_call(native: Native) -> Option<MathCall> {
    if let Some(call) = math_rounding_call(native) {
        return Some(call);
    }
    if let Some(call) = math_structural_call(native) {
        return Some(call);
    }
    if let Some(call) = math_libm_call(native) {
        return Some(call);
    }
    math_libm_hyperbolic_call(native)
}

/// The Math functions that round or take a sign, which `FloatUnary` names.
const fn math_rounding_call(native: Native) -> Option<MathCall> {
    use MathCall::Unary;
    Some(match native {
        Native::MathFloor => Unary(FloatUnary::Floor),
        Native::MathAbs => Unary(FloatUnary::Abs),
        Native::MathCeil => Unary(FloatUnary::Ceil),
        Native::MathRound => Unary(FloatUnary::Round),
        Native::MathTrunc => Unary(FloatUnary::Trunc),
        Native::MathSqrt => Unary(FloatUnary::Sqrt),
        Native::MathFround => Unary(FloatUnary::Fround),
        Native::MathSign => Unary(FloatUnary::Sign),
        _ => return None,
    })
}

/// The Math functions with a structural form: bit counts, extremes, products and binary functions.
const fn math_structural_call(native: Native) -> Option<MathCall> {
    use MathCall::{Binary, Extreme, Imul, LeadingZeros};
    Some(match native {
        Native::MathClz32 => LeadingZeros,
        Native::MathMax => Extreme(true),
        Native::MathMin => Extreme(false),
        Native::MathImul => Imul,
        Native::MathPow => Binary(crate::staged::math::power),
        Native::MathAtan2 => Binary(crate::staged::math::atan2),
        _ => return None,
    })
}

/// The Math functions computed by libm in their first group, as `MathCall::Libm` names them.
const fn math_libm_call(native: Native) -> Option<MathCall> {
    use crate::staged::math::{atan, atanh, cbrt, f16_round};
    use MathCall::Libm;
    Some(match native {
        Native::MathF16Round => Libm(f16_round),
        Native::MathAtanh => Libm(atanh),
        Native::MathAtan => Libm(atan),
        Native::MathCbrt => Libm(cbrt),
        Native::MathAcos => Libm(f64::acos),
        Native::MathAsin => Libm(f64::asin),
        Native::MathCos => Libm(f64::cos),
        _ => return math_libm_exponential_call(native),
    })
}

/// The Math functions computed by libm in their second group: the exponential and trigonometric ones.
const fn math_libm_exponential_call(native: Native) -> Option<MathCall> {
    use MathCall::Libm;
    Some(match native {
        Native::MathExp => Libm(f64::exp),
        Native::MathSin => Libm(f64::sin),
        Native::MathTan => Libm(f64::tan),
        Native::MathAcosh => Libm(f64::acosh),
        Native::MathAsinh => Libm(f64::asinh),
        Native::MathCosh => Libm(f64::cosh),
        Native::MathExpm1 => Libm(f64::exp_m1),
        _ => return None,
    })
}

/// The last libm group: the logarithms and the hyperbolic sine and tangent.
const fn math_libm_hyperbolic_call(native: Native) -> Option<MathCall> {
    use MathCall::Libm;
    Some(match native {
        Native::MathLog10 => Libm(f64::log10),
        Native::MathLog1p => Libm(f64::ln_1p),
        Native::MathLog => Libm(crate::staged::math::log),
        Native::MathLog2 => Libm(f64::log2),
        Native::MathSinh => Libm(f64::sinh),
        Native::MathTanh => Libm(f64::tanh),
        _ => return None,
    })
}

/// The value of a call of the Math function `native` (`math_call`) with Number arguments, as
/// `staged::call_native::math_call` computes it, int32 fast paths included. `None` where an argument
/// is no Number (the native converts it, and may run guest code) or the count is one the function
/// does not take.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn math_inline_call(native: Native, args: &[Value]) -> Option<Value> {
    concrete_math_call(math_call(native)?, args)
}

/// The value of a Math function of Number values that reads two (`Math.pow`, `Math.atan2`,
/// `Math.imul`, a missing one NaN or `undefined`, as its conversion makes it), or of any count
/// for `Math.max` and `Math.min`; `None` for a function of one Number. Each runs no guest code.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn math_numbers(native: Native, values: &[f64]) -> Option<f64> {
    match math_call(native)? {
        MathCall::Extreme(maximum) => Some(
            values
                .iter()
                .fold(MathCall::extreme_start(maximum), |result, &number| {
                    float_extreme(maximum, result, number)
                }),
        ),
        call @ (MathCall::Binary(_) | MathCall::Imul) => {
            let args: SmallVec<[Value; 2]> = values
                .iter()
                .take(BINARY_MATH_ARGUMENTS)
                .map(|&number| Value::number(number))
                .collect();
            concrete_math_call(call, &args)?.as_number()
        }
        MathCall::Unary(_) | MathCall::LeadingZeros | MathCall::Libm(_) => None,
    }
}

/// Whether a call of `native` with Number arguments is a Math function's value that
/// `math_inline_call` computes (`math_call`).
pub fn math_numbers_inline(native: Native) -> bool {
    math_call(native).is_some()
}

/// The value of a Math function of one Number argument (`Math.sqrt` and its kin); `None`
/// for any other native. Such a function reads only its first argument.
pub(super) fn math_unary_call(native: Native, args: &[Value]) -> Option<Value> {
    math_unary(native, args.first()?.as_number()?).map(Value::number)
}

/// The value of a Math function of one Number (`math_call`, `MathCall::reads_one_number`), as
/// `staged::call_native::math_call` computes it. `None` for any other function.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn math_unary(native: Native, value: f64) -> Option<f64> {
    let call = math_call(native).filter(|call| call.reads_one_number())?;
    concrete_math_call(call, &[Value::number(value)])?.as_number()
}

/// Whether `native` is a Math function of one Number, which `math_unary` computes.
pub(super) fn is_math_unary(native: Native) -> bool {
    math_call(native).is_some_and(MathCall::reads_one_number)
}
