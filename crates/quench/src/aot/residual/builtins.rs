//! The builtins of the global object a residual image calls. Each is a row of the runtime's native rows
//! (`native_rows::holder_native`), and the residual answers a call from the argument kinds alone, at compile time.
//! A call the kinds do not prove declines the compile: the residual has no fallback to the engine's conversion.

use super::kinds::Val;
use quench_runtime::staged::call_native::MathCall;
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::{Holder, holder_native};
use quench_runtime::vm::number;
use quench_runtime::vm::string_extra::parse_integer;

/// The builtins of the global object the residual answers: `parseInt`.
const GLOBAL_BUILTINS: [Native; 1] = [Native::ParseInt];

/// The radix `parseInt` reads when it is absent: 0, which takes the radix from the text.
const RADIX_ABSENT: i32 = 0;

/// The most arguments a `Math.min` or `Math.max` row takes (`MathCall::Extreme`); a missing one is the identity.
const MAX_EXTREME_ARGUMENTS: usize = 2;

/// The radix of the decimal digits, the only radix a residual call answers.
const DECIMAL_RADIX: i64 = 10;

/// The value a global name reads when it names one of `GLOBAL_BUILTINS`.
pub(super) fn global(name: &str) -> Option<Val> {
    let native = holder_native(Holder::GlobalObject, name)?;
    GLOBAL_BUILTINS.contains(&native).then_some(Val::Builtin(native))
}

/// The row of a Math function the staged rows lower without an edge (`MathCall::Unary`, `MathCall::Extreme`), which
/// `closed_math::math_row` emits over the Emit stage.
pub(super) fn math_row(native: Native) -> Option<MathCall> {
    number::math_call(native).filter(|call| matches!(call, MathCall::Unary(_) | MathCall::Extreme(_)))
}

/// The answer of builtin `native` called with `arguments`, by their kinds; a call the kinds do not prove declines.
pub(super) fn call(native: Native, arguments: &[Val]) -> Result<Val, String> {
    match (native, math_row(native)) {
        (Native::ParseInt, _) => parse_int(arguments),
        (_, Some(call)) => math(call, arguments),
        (other, None) => Err(format!("a call of the builtin {other:?}")),
    }
}

/// A Math row's call: its operands are Numbers (an Int's Number, widened where it is emitted), of the count the row
/// takes; its result is a Number.
fn math(call: MathCall, arguments: &[Val]) -> Result<Val, String> {
    let count = match call {
        MathCall::Unary(_) => 1..=1,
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
            Val::Number | Val::Int(_) => {}
            other => return Err(format!("a Math row of {other:?}")),
        }
    }
    Ok(Val::Number)
}

/// `parseInt(value)`, or `parseInt(value, 10)`. An integer answers its own value: its ToString reads back as
/// itself, and an int32 is never negative zero. A Static text answers the int32 the engine's conversion reads
/// from it, folded here; a text that is no int32 (NaN, -0, out of range) declines.
fn parse_int(arguments: &[Val]) -> Result<Val, String> {
    let (text, radix) = match arguments {
        [text] => (text, RADIX_ABSENT),
        [text, Val::Int(radix)] if radix.min == DECIMAL_RADIX && radix.max == DECIMAL_RADIX => {
            (text, DECIMAL_RADIX as i32)
        }
        _ => return Err(format!("parseInt with arguments {arguments:?}")),
    };
    match text {
        Val::Int(range) if fits_int32(range) => Ok(Val::Int(*range)),
        Val::Text(text) => int32_of_text(text, radix),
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
