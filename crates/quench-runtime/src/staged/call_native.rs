//! A call site's in-place call of a native, as staged rows: the admission of the native the lane
//! proved the site's callee to be (`guard::same_word`; the identity is a dependency of the lane's
//! generation, which a collection or another realm restarts), and the value of a Math function of Number
//! arguments (`math_call`), the int32 fast paths included. The interpreter runs them on machine
//! words (`Concrete`, the `concrete_*` wrappers) from the native call handlers
//! (`vm/dispatch_fast/native_calls.rs`) and from `vm::number::math_inline_call`; a tier that emits
//! them computes the same words. A row leaves at its `miss` for any case the native's own steps
//! decide: another callee, an argument that is no Number, an argument count the row does not take.

use super::concrete_projection::concrete_projection;
use super::math::FloatUnary;
use super::numeric::{Domain, NumericStage};
use super::region::Region;
use super::value::{Kind, int_word, is_kind};
use super::{Stage, word_bytes, word_offset};
use crate::Value;
use crate::bytecode::Register;
use crate::vm::operations::{NumberArithmetic, NumberRelation};

#[path = "call_native/number_natives.rs"]
mod number_natives;
pub use number_natives::{MathCall, NumberNative, concrete_math_call};
use number_natives::{number_predicate_of, same_value_of};

concrete_projection!(
    /// `guard::same_word` on machine words, for the interpreter's native call handlers.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_admit_identity(callee: u64, expected: u64) -> bool => super::guard::same_word, admitted
);

/// The registers of a call site's in-place native call: its callee, receiver, first argument (the
/// window the arguments lie in) and result.
#[derive(Clone, Copy, Debug)]
pub struct InPlaceCall {
    pub callee: Register,
    pub receiver: Register,
    pub arguments: Register,
    pub result: Register,
}

/// A tier's in-place body of the native a site's row runs: the value word for `receiver` and the
/// arguments at the address `arguments`, or `None` (leaving at `miss`, before any write) where the
/// native's own steps decide. The interpreter's body is `Vm::in_place_native_value`; the b-jit's
/// builtin rows prepare their operands and run the shared native steps (`step_string_native_of`,
/// `step_number_native_of`, `builtins::step_array_native_of`).
pub trait InPlaceBody<S: Stage> {
    fn in_place_value(
        &mut self,
        stage: &mut S,
        receiver: S::Word,
        arguments: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word>;
}

/// The in-place call of a native at a site whose registers lie in the file at `registers`: the
/// callee admitted against the identity the tier proved for it (`guard::same_word`; the identity is a dependency of the lane's generation, which a collection or another realm restarts), the body over
/// the receiver and the argument window where it lies, and its value stored to the result register.
/// The one step of an in-place native call: the interpreter's in-place handlers
/// (`lane_call_in_place`) and the b-jit's builtin rows run it. `None` (leaving at `miss`, before any
/// write) where the callee is another or the body declines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_in_place_call_of<S: Stage, B: InPlaceBody<S>>(
    stage: &mut S,
    body: &mut B,
    registers: S::Word,
    identity: S::Word,
    call: InPlaceCall,
    miss: S::Miss,
) -> Option<S::Word> {
    let callee = stage.load_u64(Region::Frame.mutable(), registers, word_offset(call.callee));
    super::guard::same_word(stage, callee, identity, miss)?;
    let receiver = stage.load_u64(
        Region::Frame.mutable(),
        registers,
        word_offset(call.receiver),
    );
    let arguments = stage.add_imm(registers, word_bytes(call.arguments.raw()));
    let value = body.in_place_value(stage, receiver, arguments, miss)?;
    stage.store_u64(
        Region::Frame.mutable(),
        registers,
        word_offset(call.result),
        value,
    );
    Some(value)
}

/// The arguments a binary math function reads.
pub(super) const MATH_BINARY_ARITY: u16 = 2;

/// The binary64 word of the Number value word `bits`: an int32 widened, a double as it is. `None`
/// (leaving at `miss`) for any other value, which the native converts.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_word<S: NumericStage>(stage: &mut S, bits: S::Word, miss: S::Miss) -> Option<S::Word> {
    let int = is_kind(stage, bits, Kind::Int32);
    let double = is_kind(stage, bits, Kind::Double);
    let number = stage.any(int, double);
    stage.guard(number, miss)?;
    Some(stage.choose(
        int,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let payload = stage.narrow(bits);
            stage.i32_to_f64(payload)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.f64_from_bits(bits),
    ))
}

/// The value word of the int32 word `payload` (`Value::integer`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int_value<S: NumericStage>(stage: &mut S, payload: S::Word) -> S::Word {
    let payload = stage.uextend32(payload);
    int_word(stage, payload)
}

/// The value word of `call` of the Number value words `args`, as the native returns it: `None`
/// (leaving at `miss`) where an argument is no Number, and, decided by the site's argument count,
/// for a count the function's Number steps do not cover (a one-argument function passed none or
/// two, any function passed more than two), or a function no stage runs (`Libm`, `Binary`).
///
/// An int32 result is the int32 the double path would box to (`Value::number` stores an integral
/// double in int32 range other than -0 as that int32), so the int32 fast paths of `Math.abs`,
/// `Math.max`, `Math.min` and `Math.imul` change no result: they skip the conversions.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn math_call<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    args: &[S::Word],
    miss: S::Miss,
) -> Option<S::Word> {
    match *args {
        [only] => math_call_of_one(stage, call, only, miss),
        [left, right] => math_call_of_two(stage, call, (left, right), miss),
        [] => math_call_of_none(stage, call),
        _ => None,
    }
}

/// `math_call` of two argument words: the pair steps of `Math.max`, `Math.min` and `Math.imul`.
fn math_call_of_two<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    pair: (S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    match call {
        MathCall::Extreme(maximum) => extreme_pair(stage, maximum, pair, miss),
        MathCall::Imul => imul_pair(stage, pair, miss),
        MathCall::Unary { .. } | MathCall::LeadingZeros | MathCall::Libm { .. } | MathCall::Binary { .. } => {
            None
        }
    }
}

/// `math_call` of no argument words: `Math.max()` and `Math.min()` fold to their start, and
/// `Math.imul()` multiplies two `undefined`s.
fn math_call_of_none<S: NumericStage>(stage: &mut S, call: MathCall) -> Option<S::Word> {
    match call {
        MathCall::Extreme(maximum) => {
            let start = super::Float64::constant(stage, MathCall::extreme_start(maximum));
            Some(stage.box_number(start))
        }
        MathCall::Imul => {
            // Both arguments are `undefined`, whose ToInt32 is 0.
            let zero = stage.i32_constant(0);
            Some(int_value(stage, zero))
        }
        MathCall::Unary { .. } | MathCall::LeadingZeros | MathCall::Libm { .. } | MathCall::Binary { .. } => {
            None
        }
    }
}

/// `math_call` of one argument, the value word `only`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn math_call_of_one<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    only: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    if matches!(call, MathCall::Unary(FloatUnary::Abs)) {
        return absolute(stage, only, miss);
    }
    let number = number_word(stage, only, miss)?;
    if matches!(call, MathCall::Imul) {
        // The missing argument is `undefined`, whose ToInt32 is 0: the product is 0, once the
        // given argument is a Number.
        let zero = stage.i32_constant(0);
        return Some(int_value(stage, zero));
    }
    // ToUint32 and ToInt32 share their low 32 bits, which `Math.clz32` reads.
    let operand = match math_operands(call) {
        Domain::Int32 => stage.to_int32(number, miss)?,
        Domain::Float64 => number,
    };
    math_value(stage, call, &[operand])
}

/// The domain a Math row reads its operands in: int32 words for `Math.imul` and `Math.clz32`
/// (after ToInt32), binary64 words for the rest.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn math_operands(call: MathCall) -> Domain {
    match call {
        MathCall::Imul | MathCall::LeadingZeros => Domain::Int32,
        MathCall::Unary { .. } |
        MathCall::Extreme { .. } |
        MathCall::Libm { .. } |
        MathCall::Binary { .. } => Domain::Float64,
    }
}

/// The Math row `call` of `operands`, words of its domain (`math_operands`): its result word and
/// the result's domain (an int32 for `Math.imul` and `Math.clz32`, else a binary64). The one
/// definition of each row's operation, which the value-word step (`math_call`) and the u-jit's
/// unboxed lowering both run. `None` for a call with no row, or another operand count.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn math_of_operands<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    operands: &[S::Word],
) -> Option<(Domain, S::Word)> {
    match *operands {
        [left, right] => math_of_two(stage, call, left, right),
        [only] => math_of_one(stage, call, only),
        _ => None,
    }
}

/// `math_of_operands` of two operand words: the int32 `Math.imul` and the binary64 `Math.max` and
/// `Math.min`.
fn math_of_two<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    left: S::Word,
    right: S::Word,
) -> Option<(Domain, S::Word)> {
    Some(match call {
        MathCall::Imul => (Domain::Int32, super::math::multiply(stage, left, right)),
        MathCall::Extreme(maximum) => (
            Domain::Float64,
            super::math::extreme(stage, maximum, left, right),
        ),
        MathCall::Unary { .. } | MathCall::LeadingZeros | MathCall::Libm { .. } | MathCall::Binary { .. } => {
            return None;
        }
    })
}

/// `math_of_operands` of one operand word: the unary rows, and `Math.max` or `Math.min` folded from
/// their start.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn math_of_one<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    only: S::Word,
) -> Option<(Domain, S::Word)> {
    Some(match call {
        MathCall::LeadingZeros => (Domain::Int32, super::math::count_leading_zeros(stage, only)),
        MathCall::Unary(operation) => (Domain::Float64, super::math::unary(stage, operation, only)),
        MathCall::Extreme(maximum) => {
            let start = stage.f64_constant(MathCall::extreme_start(maximum));
            (
                Domain::Float64,
                super::math::extreme(stage, maximum, start, only),
            )
        }
        MathCall::Imul | MathCall::Libm { .. } | MathCall::Binary { .. } => return None,
    })
}

/// Read a proven numeric call through the same operand and result facts as
/// arithmetic rows. Both analysis and Emit take the result domain from the
/// interpreter's operation, including its decision about operand count.
pub fn math_from_frame<S: NumericStage, F: super::ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    call: MathCall,
    first: Register,
    second: Option<Register>,
) -> Option<(S::Word, F::Fact)> {
    let mut read = |register| {
        let operand = crate::bytecode::Operand::register(register);
        let miss = frame.miss();
        match math_operands(call) {
            Domain::Int32 => Some(frame.int32_operand(stage, operand, miss)?.word()),
            Domain::Float64 => Some(frame.number_operand(stage, operand, miss)?.word()),
        }
    };
    let left = read(first)?;
    let (domain, word) = match second {
        Some(register) => {
            let right = read(register)?;
            math_of_operands(stage, call, &[left, right])?
        }
        None => math_of_operands(stage, call, &[left])?,
    };
    let fact = match domain {
        Domain::Int32 => frame.int_fact(),
        Domain::Float64 => frame.number_fact(),
    };
    Some((word, fact))
}

/// `math_of_operands` as a value word: an int32 result tagged, a binary64 boxed.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn math_value<S: NumericStage>(
    stage: &mut S,
    call: MathCall,
    operands: &[S::Word],
) -> Option<S::Word> {
    match math_of_operands(stage, call, operands)? {
        (Domain::Int32, word) => Some(int_value(stage, word)),
        (_, word) => Some(stage.box_number(super::Float64::of_row(word))),
    }
}

/// `Math.abs` of the value word `only`: an int32 other than `i32::MIN` by negation, whose result
/// is an int32 again; any other Number by the double's magnitude.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn absolute<S: NumericStage>(stage: &mut S, only: S::Word, miss: S::Miss) -> Option<S::Word> {
    let int = is_kind(stage, only, Kind::Int32);
    let not_minimum = stage.ne_imm(only, Value::integer(i32::MIN).to_bits());
    let negatable = stage.all(int, not_minimum);
    stage.choose_leaving(
        negatable,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let payload = stage.narrow(only);
            let negative = stage.i32_is_negative(payload);
            let zero = stage.i32_constant(0);
            let (negated, _) = stage.int_arithmetic(NumberArithmetic::Subtract, zero, payload);
            let magnitude = stage.select(negative, negated, payload);
            Some(int_value(stage, magnitude))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let number = number_word(stage, only, miss)?;
            let result = stage.float_unary(FloatUnary::Abs, number);
            Some(stage.box_number(super::Float64::of_row(result)))
        },
    )
}

/// `Math.max` (`maximum`) or `Math.min` of two value words: two int32s by their int32 order, any
/// other two Numbers by `float_extreme`. The native folds from `MathCall::extreme_start`, which
/// `float_extreme` of any Number returns unchanged (a NaN as a NaN), so the pair alone decides.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn extreme_pair<S: NumericStage>(
    stage: &mut S,
    maximum: bool,
    (left, right): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    let (left_int, right_int) = (is_kind(stage, left, Kind::Int32), is_kind(stage, right, Kind::Int32));
    let ints = stage.all(left_int, right_int);
    stage.choose_leaving(
        ints,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let (x, y) = (stage.narrow(left), stage.narrow(right));
            let chosen = super::math::int_extreme(stage, maximum, x, y);
            Some(int_value(stage, chosen))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let x = number_word(stage, left, miss)?;
            let y = number_word(stage, right, miss)?;
            math_value(stage, MathCall::Extreme(maximum), &[x, y])
        },
    )
}

/// `Math.imul` of two value words: the wrapping product of two int32s as they are (ToInt32 of an
/// int32 is itself), of any other two Numbers after their ToInt32.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn imul_pair<S: NumericStage>(
    stage: &mut S,
    (left, right): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    let (left_int, right_int) = (is_kind(stage, left, Kind::Int32), is_kind(stage, right, Kind::Int32));
    let ints = stage.all(left_int, right_int);
    stage.choose_leaving(
        ints,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let (x, y) = (stage.narrow(left), stage.narrow(right));
            math_value(stage, MathCall::Imul, &[x, y])
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let x = number_word(stage, left, miss)?;
            let y = number_word(stage, right, miss)?;
            let x = stage.to_int32(x, miss)?;
            let y = stage.to_int32(y, miss)?;
            math_value(stage, MathCall::Imul, &[x, y])
        },
    )
}

/// The value word `native` answers for the value words `args`: the one step of a native of
/// Numbers, on any numeric stage. `None` (leaving at `miss`) for any case the native's own steps
/// decide (`math_call`; for `Number.isInteger`, an argument that is no Number).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_number_native_of<S: NumericStage>(
    stage: &mut S,
    native: NumberNative,
    args: &[S::Word],
    miss: S::Miss,
) -> Option<S::Word> {
    match native {
        NumberNative::Math(call) => math_call(stage, call, args, miss),
        NumberNative::SameValue => same_value_of(stage, args, miss),
        NumberNative::IsInteger
        | NumberNative::IsSafeInteger
        | NumberNative::IsNaN
        | NumberNative::IsFinite => number_predicate_of(stage, native, args, miss),
    }
}

/// The largest integer a double holds exactly with all smaller ones, 2^53 - 1.
const MAX_SAFE_INTEGER: f64 = 9007199254740991.0;

/// The boolean value word of `cond`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn boolean_word<S: Stage>(stage: &mut S, cond: S::Cond) -> S::Word {
    let (yes, no) = (
        stage.constant(Value::boolean(true).to_bits()),
        stage.constant(Value::boolean(false).to_bits()),
    );
    stage.select(cond, yes, no)
}

#[cfg(test)]
mod tests;
