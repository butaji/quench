//! The Number natives of `call_native`: the Math function table (`MathCall`) with its interpreter
//! entries, `NumberNative`, and the bodies of its SameValue and `Number.is*` answers (dispatched by
//! `step_number_native_of`).

use super::*;
use crate::staged::{Concrete, builtins};
use crate::staged::concrete_projection::concrete_projection;

/// A Math function of Number arguments: the one table of them (`vm::number::math_call`), from which
/// each tier derives its dispatch.
// No equality: it holds function pointers, whose addresses name no function uniquely.
#[derive(Clone, Copy, Debug)]
pub enum MathCall {
    /// A machine operation of one Number (`staged::math::float_unary`), `Math.sign` included.
    Unary(FloatUnary),
    /// `Math.max` (true) or `Math.min` (false) of any count of Numbers.
    Extreme(bool),
    /// `Math.imul`: the wrapping product of the arguments' ToInt32.
    Imul,
    /// `Math.clz32`: the leading zero bits of the argument's ToUint32, as an int32.
    LeadingZeros,
    /// A libm function of one Number, or a body the stages do not run (`Math.atanh`, `Math.cos`, ...).
    Libm(fn(f64) -> f64),
    /// `Math.pow` or `Math.atan2`: a function of two Numbers, which no stage runs.
    Binary(fn(f64, f64) -> f64),
}

impl MathCall {
    /// The value `Math.max` (`maximum`) or `Math.min` folds its arguments from, and returns for
    /// none: the identity of the extreme, which a NaN argument still overrides.
    #[inline]
    pub(crate) const fn extreme_start(maximum: bool) -> f64 {
        if maximum {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
    }

    /// Whether a stage runs the function as a row (`math_call`), which native code lowers inline:
    /// every function but the libm and two-Number bodies.
    pub const fn is_row(self) -> bool {
        !matches!(self, Self::Libm(_) | Self::Binary(_))
    }

    /// Whether the function takes one Number (`Math.sqrt`, `Math.clz32`, `Math.sin`, ...).
    #[inline]
    pub(crate) const fn reads_one_number(self) -> bool {
        matches!(self, Self::Unary(_) | Self::LeadingZeros | Self::Libm(_))
    }

    /// The number of arguments the function's operation reads: two for the binary functions, else one.
    #[inline]
    pub const fn arity(self) -> u16 {
        match self {
            Self::Extreme(_) | Self::Imul | Self::Binary(_) => MATH_BINARY_ARITY,
            Self::Unary(_) | Self::LeadingZeros | Self::Libm(_) => 1,
        }
    }
}

/// A native whose value is a function of Number value words: a Math function (`math_call`) or
/// `Number.isInteger`. The interpreter (`concrete_math_call`, `builtins::concrete_is_integral`) and
/// the b-jit's builtin rows run it through the one step, `step_number_native_of`.
#[derive(Clone, Copy, Debug)]
pub enum NumberNative {
    /// A Math function of Numbers.
    Math(MathCall),
    /// `Number.isInteger` of its one argument.
    IsInteger,
    /// `Number.isSafeInteger` of its one argument.
    IsSafeInteger,
    /// `Number.isNaN` of its one argument.
    IsNaN,
    /// `Number.isFinite` of its one argument.
    IsFinite,
    /// SameValue of its two Number arguments (`Object.is`): NaN is itself, `+0` is not `-0`.
    SameValue,
}
concrete_projection!(
    /// `math_call` of `call` on the interpreter's values, for the interpreter's Math calls.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_math_call(call: MathCall, args: &[Value]) -> Option<Value> => math_call_of, direct
);

/// `math_call` of `call` on the interpreter's values, and the bodies no stage runs: a libm function
/// of one Number, or a two-Number function, whose missing argument is `undefined`, a NaN.
/// `None` for any argument or count the row leaves at its miss.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn math_call_of(call: MathCall, args: &[Value]) -> Option<Value> {
    match (call, args) {
        (MathCall::Libm(operation), &[only]) => Some(Value::number(operation(only.as_number()?))),
        (MathCall::Binary(operation), _) if args.len() <= MATH_BINARY_ARITY as usize => {
            let argument = |index: usize| {
                args.get(index)
                    .map_or(Some(f64::NAN), |value| value.as_number())
            };
            Some(Value::number(operation(argument(0)?, argument(1)?)))
        }
        _ => concrete_row(call, args),
    }
}

/// `math_call` of `call` on the interpreter's values, for the stage rows.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn concrete_row(call: MathCall, args: &[Value]) -> Option<Value> {
    let stage = &mut Concrete::new();
    match *args {
        [] => step_number_native_of(stage, NumberNative::Math(call), &[], ()),
        [only] => step_number_native_of(stage, NumberNative::Math(call), &[only.to_bits()], ()),
        [left, right] => step_number_native_of(
            stage,
            NumberNative::Math(call),
            &[left.to_bits(), right.to_bits()],
            (),
        ),
        _ => None,
    }
    .map(Value::from_bits)
}

/// SameValue of two Number arguments: NaN is itself, and `+0` is not `-0`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn same_value_of<S: NumericStage>(
    stage: &mut S,
    args: &[S::Word],
    miss: S::Miss,
) -> Option<S::Word> {
    let &[left, right] = args else { return None };
    let (a, b) = (
        number_word(stage, left, miss)?,
        number_word(stage, right, miss)?,
    );
    let equal = stage.relation(NumberRelation::Equal, Domain::Float64, a, b);
    Some(stage.choose(
        equal,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| equal_same_value(stage, a, b),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| both_not_a_number(stage, a, b),
    ))
}

/// SameValue of two equal Numbers `a` and `b`: their zeros differ in sign exactly where their
/// reciprocals are opposite infinities, and any other equal pair is the same.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn equal_same_value<S: NumericStage>(stage: &mut S, a: S::Word, b: S::Word) -> S::Word {
    let zero = stage.f64_constant(0.0);
    let zeros = stage.relation(NumberRelation::Equal, Domain::Float64, a, zero);
    stage.choose(
        zeros,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let one = stage.f64_constant(1.0);
            let (left, right) = (
                stage.float_arithmetic(NumberArithmetic::Divide, one, a),
                stage.float_arithmetic(NumberArithmetic::Divide, one, b),
            );
            let same = stage.relation(NumberRelation::Equal, Domain::Float64, left, right);
            boolean_word(stage, same)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(Value::boolean(true).to_bits()),
    )
}

/// SameValue of two Numbers that are not equal: the same only when both are NaN.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn both_not_a_number<S: NumericStage>(stage: &mut S, a: S::Word, b: S::Word) -> S::Word {
    let (ordered_a, ordered_b) = (
        stage.relation(NumberRelation::Equal, Domain::Float64, a, a),
        stage.relation(NumberRelation::Equal, Domain::Float64, b, b),
    );
    let either = stage.any(ordered_a, ordered_b);
    let both_nan = stage.not(either);
    boolean_word(stage, both_nan)
}

/// `Number.isInteger`, `isSafeInteger`, `isNaN` and `isFinite` of their one argument.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn number_predicate_of<S: NumericStage>(
    stage: &mut S,
    native: NumberNative,
    args: &[S::Word],
    miss: S::Miss,
) -> Option<S::Word> {
    let &[value] = args else { return None };
    let int = is_kind(stage, value, Kind::Int32);
    stage.choose_leaving(
        int,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            // Every int32 is a finite, safe integer and no NaN.
            let payload = stage.narrow(value);
            let integral = builtins::is_integral(stage, Domain::Int32, payload);
            let answer = if matches!(native, NumberNative::IsNaN) {
                stage.not(integral)
            } else {
                integral
            };
            Some(boolean_word(stage, answer))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let number = number_word(stage, value, miss)?;
            let answer = float_predicate(stage, native, number);
            Some(boolean_word(stage, answer))
        },
    )
}

/// The answer of the `Number` predicate `native` to the binary64 word `number`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn float_predicate<S: NumericStage>(
    stage: &mut S,
    native: NumberNative,
    number: S::Word,
) -> S::Cond {
    match native {
        NumberNative::IsNaN => {
            let ordered = stage.relation(NumberRelation::Equal, Domain::Float64, number, number);
            stage.not(ordered)
        }
        NumberNative::IsFinite => {
            // Only an infinity or a NaN differs from itself by something other than zero.
            let spread = stage.float_arithmetic(NumberArithmetic::Subtract, number, number);
            stage.relation(NumberRelation::Equal, Domain::Float64, spread, spread)
        }
        NumberNative::IsSafeInteger => safe_integer_of(stage, number),
        _ => builtins::is_integral(stage, Domain::Float64, number),
    }
}

/// Whether the binary64 word `number` is integral and at most `MAX_SAFE_INTEGER` in magnitude.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn safe_integer_of<S: NumericStage>(stage: &mut S, number: S::Word) -> S::Cond {
    let integral = builtins::is_integral(stage, Domain::Float64, number);
    let magnitude = stage.float_unary(FloatUnary::Abs, number);
    let limit = stage.f64_constant(MAX_SAFE_INTEGER);
    let safe = stage.relation(NumberRelation::LessEqual, Domain::Float64, magnitude, limit);
    stage.all(integral, safe)
}
