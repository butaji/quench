//! The builtins of the global object a residual image calls. Each is a row of the runtime's native rows
//! (`native_rows::holder_native`), and the residual answers a call from the argument kinds alone, at compile time.
//! A call the kinds do not prove declines the compile: the residual has no fallback to the engine's conversion.

use super::kinds::{Val, INT32, RANK_INT32};
use quench_runtime::staged::call_native::MathCall;
use quench_runtime::staged::math::FloatUnary;
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::{holder_native, Holder};
use quench_runtime::vm::number;
use quench_runtime::vm::string_extra::parse_integer;
use std::cmp::Ordering;

/// The builtins of the global object the residual answers: `parseInt`.
const GLOBAL_BUILTINS: [Native; 1] = [Native::ParseInt];

/// The statics of the `Date` constructor the residual answers: `Date.now`, the clock edge's time value.
const DATE_STATICS: [Native; 1] = [Native::DateNow];

/// The methods of `Date.prototype` the residual answers: those that read a Date's time value, which it holds whole.
const DATE_METHODS: [Native; 2] = [Native::DateGetTime, Native::DateValueOf];

/// The radix `parseInt` reads when it is absent: 0, which takes the radix from the text.
const RADIX_ABSENT: i32 = 0;

/// The most arguments a `Math.min` or `Math.max` row takes (`MathCall::Extreme`); a missing one is the identity.
const MAX_EXTREME_ARGUMENTS: usize = 2;
/// The operands of `Math.imul`, which takes two.
const IMUL_ARGUMENTS: usize = 2;

/// The radix of the decimal digits, in which an integer's ToString reads back as itself.
const DECIMAL_RADIX: i64 = 10;

/// The value a global name reads when it names one of `GLOBAL_BUILTINS`.
pub(super) fn global(name: &str) -> Option<Val> {
    let native = holder_native(Holder::GlobalObject, name)?;
    GLOBAL_BUILTINS
        .contains(&native)
        .then_some(Val::Builtin(native))
}

/// The value `Date.name` reads when it names one of `DATE_STATICS` (no program writes the intrinsic).
pub(super) fn date_static(name: &str) -> Option<Val> {
    holder_native(Holder::DateConstructor, name)
        .filter(|native| DATE_STATICS.contains(native))
        .map(Val::Builtin)
}

/// The value `date.name` reads when it names one of `DATE_METHODS` (no program writes the intrinsic prototype).
pub(super) fn date_method(name: &str) -> Option<Val> {
    holder_native(Holder::DatePrototype, name)
        .filter(|native| DATE_METHODS.contains(native))
        .map(Val::Builtin)
}

/// The row of a Math function the staged rows lower without an edge (`MathCall::Unary`, `MathCall::Extreme`,
/// `MathCall::Imul`), which `closed_math::math_row` emits over the Emit stage.
pub(super) fn math_row(native: Native) -> Option<MathCall> {
    number::math_call(native).filter(|call| {
        matches!(
            call,
            MathCall::Unary(_) | MathCall::Extreme(_) | MathCall::Imul
        )
    })
}

/// The answer of builtin `native` called with `arguments`, by their kinds; a call the kinds do not prove declines.
pub(super) fn call(native: Native, receiver: &Val, arguments: &[Val]) -> Result<Val, String> {
    match (native, math_row(native)) {
        (Native::ParseInt, _) => parse_int(arguments),
        // `Date.now()` and a Date's time value: a Number whatever the arguments, which none of them reads.
        (Native::DateNow, _) => Ok(Val::Number),
        (_, _) if DATE_METHODS.contains(&native) => match receiver {
            Val::Date => Ok(Val::Number),
            Val::Unset => Ok(Val::Unset),
            other => Err(format!("a Date method of {other:?}")),
        },
        (_, Some(call)) => math(call, arguments),
        (other, None) => Err(format!("a call of the builtin {other:?}")),
    }
}

/// A Math row's call: its operands are Numbers (an Int's Number, widened where it is emitted), of the count the row
/// takes; its result is a Number, or an int32 for `Math.imul`.
fn math(call: MathCall, arguments: &[Val]) -> Result<Val, String> {
    let count = match call {
        MathCall::Unary(_) => 1..=1,
        // Two operands: a missing one is `undefined`, whose ToInt32 is 0, which the residual does not emit.
        MathCall::Imul => IMUL_ARGUMENTS..=IMUL_ARGUMENTS,
        _ => 1..=MAX_EXTREME_ARGUMENTS,
    };
    if !count.contains(&arguments.len()) {
        return Err(format!("a Math row of {} arguments", arguments.len()));
    }
    // An operand no round has solved yet: the call's result follows in a later round (as `ops::binary`'s).
    if arguments.contains(&Val::Unset) {
        return Ok(Val::Unset);
    }
    for argument in arguments {
        match argument {
            Val::Number
            | Val::Real(..)
            | Val::Integer(_)
            | Val::Int(_)
            | Val::NumberOptional(false) => {}
            other => return Err(format!("a Math row of {other:?}")),
        }
    }
    let rounded = match (call, arguments) {
        (MathCall::Unary(operation), [argument]) => rounding(operation, argument),
        // The wrapping product of two ToInt32s is an int32 whatever the operands.
        (MathCall::Imul, _) => Some(INT32),
        (MathCall::Extreme(maximum), arguments) => extreme(maximum, arguments),
        _ => None,
    };
    Ok(rounded.unwrap_or(Val::Number))
}

/// The kind `Math.max` (`maximum`) or `Math.min` of integer `arguments` is: one of them, so an integer between the
/// extremes of their bounds, an int32 where every argument is one and an `Integer` (its binary64 word) otherwise. Any
/// other operand keeps the Number (`None`).
fn extreme(maximum: bool, arguments: &[Val]) -> Option<Val> {
    let ranges = arguments
        .iter()
        .map(Val::integer)
        .collect::<Option<Vec<IntRange>>>()?;
    let pick = |a: i64, b: i64| if maximum { a.max(b) } else { a.min(b) };
    let first = ranges.first()?;
    let (low, high) = ranges
        .iter()
        .fold((first.min, first.max), |(low, high), range| {
            (pick(low, range.min), pick(high, range.max))
        });
    let range = IntRange::bounds(low, high)?;
    Some(
        match arguments
            .iter()
            .all(|argument| argument.rank() == Some(RANK_INT32))
        {
            true => Val::Int(range),
            false => Val::Integer(range),
        },
    )
}

/// The kind `Math.floor`, `Math.ceil` or `Math.trunc` of `argument` is, where it is an integer: an integer is its own
/// (exact), and a Number `Val::Real` in an interval maps to the range its rounded endpoints bound, an int32 or an
/// `Integer`. A `-0` answer
/// is no int32, so a rounding that could give one (`ceil` and `trunc` of an interval reaching into `(-1, -0]`, `floor`
/// of an interval holding `-0`) keeps the Number (`None`).
fn rounding(operation: FloatUnary, argument: &Val) -> Option<Val> {
    let (low, high, negative_zero) = match (operation, argument) {
        (
            FloatUnary::Floor | FloatUnary::Ceil | FloatUnary::Trunc,
            Val::Int(_) | Val::Integer(_),
        ) => {
            return Some(argument.clone());
        }
        (FloatUnary::Floor | FloatUnary::Ceil | FloatUnary::Trunc, Val::Real(..)) => {
            finite_interval(argument)?
        }
        _ => return None,
    };
    if !rounds_without_negative_zero(operation, low, high, negative_zero) {
        return None;
    }
    let round = match operation {
        FloatUnary::Floor => f64::floor,
        FloatUnary::Ceil => f64::ceil,
        _ => f64::trunc,
    };
    let range = IntRange::bounds(round(low) as i64, round(high) as i64)?;
    // Past int32 the rounded Number is an `Integer`, its own word (a bound past `i64` saturates, as `integral` reads).
    Some(match range.fits_int32() {
        true => Val::Int(range),
        false => Val::Integer(range),
    })
}

/// Whether rounding the interval `low..=high` by `operation` never answers `-0`, which only `ceil` and `trunc` answer for
/// a member in `(-1, -0]`: an interval of `[+0, ..)` or `(.., -1]` has none, and `floor` answers `-0` only for a member
/// `-0` itself (`negative_zero` says the interval holds it).
fn rounds_without_negative_zero(
    operation: FloatUnary,
    low: f64,
    high: f64,
    negative_zero: bool,
) -> bool {
    let from_positive_zero = low.total_cmp(&0.0) != Ordering::Less && !negative_zero;
    let at_most_minus_one = high.total_cmp(&-1.0) != Ordering::Greater;
    match operation {
        FloatUnary::Floor => !negative_zero,
        _ => from_positive_zero || at_most_minus_one,
    }
}

/// The bounds and `-0` flag of an interval with no NaN member and finite ends: a NaN rounds to NaN, and an infinite end
/// has no integer to round to.
fn finite_interval(kind: &Val) -> Option<(f64, f64, bool)> {
    match kind {
        Val::Real(low, high, zero, false) if low.is_finite() && high.is_finite() => {
            Some((*low, *high, *zero))
        }
        _ => None,
    }
}

/// `parseInt(value)`, or `parseInt(value, radix)` of a radix the build holds. An integer answers its own value in the
/// decimal radix: its ToString reads back as itself, and an int32 is never negative zero. A Static text answers the
/// int32 the engine's conversion reads from it in the radix, folded here; a text that is no int32 (NaN, -0, out of
/// range) declines.
fn parse_int(arguments: &[Val]) -> Result<Val, String> {
    let (text, radix) = match arguments {
        [text] => (text, RADIX_ABSENT),
        [text, Val::Int(radix)] if radix.min == radix.max => (text, radix.min as i32),
        _ => return Err(format!("parseInt with arguments {arguments:?}")),
    };
    let decimal = radix == RADIX_ABSENT || i64::from(radix) == DECIMAL_RADIX;
    match text {
        Val::Int(range) if fits_int32(range) && decimal => Ok(Val::Int(*range)),
        Val::Text(text) => int32_of_text(&text.get(), radix),
        other => Err(format!("parseInt of {other:?}")),
    }
}

/// Whether every integer of `range` is an int32.
fn fits_int32(range: &IntRange) -> bool {
    range.min >= i64::from(i32::MIN) && range.max <= i64::from(i32::MAX)
}

/// The int32 `parseInt(text, radix)` answers, when it is one (`-0` and NaN and out-of-range values decline).
fn int32_of_text(text: &str, radix: i32) -> Result<Val, String> {
    let value = parse_integer(text, radix);
    let int = value as i32;
    let negative_zero = value == 0.0 && value.is_sign_negative();
    if f64::from(int) == value && !negative_zero {
        Ok(Val::Int(IntRange::singleton(int)))
    } else {
        Err(format!("parseInt of {text:?} is {value}, no int32"))
    }
}
