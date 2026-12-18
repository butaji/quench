//! The Number's remainder, Math and integer rows: `%`, the Math functions of one Number, `Math.min` and `Math.max`,
//! `Math.imul`, `Math.clz32`, `switch`'s case slot, and unary `-`.

use std::marker::PhantomData;
use crate::places_number::number_step;
use super::*;
use crate::stage::bound_stage;
use crate::staged::math::{FloatUnary, count_leading_zeros};
use crate::staged::NumericStage;
use crate::staged::numeric::{
    ExtremeOperation, ImulOperation, IntCaseOperation, MathOperation, RemainderOperation,
    UnaryOperation,
};

/// The staged remainder of the row's operands in `domain`; whether it produced its result.
#[inline(always)]
fn remainder<const K: u8>(frame: &mut Places, domain: Domain) -> bool {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    number_step(
        frame,
        NumberOperation::Remainder(RemainderOperation {
            destination: DEST,
            left,
            right,
            domain,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
            mode: super::mode_of(K),
        }),
        PhantomData::<numeric::kind::Remainder_>,
    )
    .is_some()
}

/// A remainder row: the int32 remainder where the row speculates int32s or both operands are ints, else the staged
/// Float64 remainder, whose exact integer path (`integral_remainder`) answers integral operands and misses on the rest, so
/// the f64 `fmod` (a call a stencil cannot hold) is never reached from a stencil.
#[inline(always)]
pub(super) fn remainder_row<const K: u8, const SPEC: bool>(mut frame: Places) -> Out {
    let done = if SPEC {
        remainder::<K>(&mut frame, Domain::Int32)
    } else {
        let ints = frame.prove_ints();
        if ints {
            remainder::<K>(&mut frame, Domain::Int32)
        } else {
            remainder::<K>(&mut frame, Domain::Float64)
        }
    };
    finish(frame, done)
}

/// `Math.min` (`MIN`) or `Math.max` of the two operands, a double.
#[inline(always)]
pub(super) fn extreme_row<const K: u8>(mut frame: Places) -> Out {
    let operation = NumberOperation::Extreme(ExtremeOperation {
        destination: DEST,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        maximum: K == MAX,
        mode: crate::staged::ArithmeticMode::Canonical,
    });
    let done = number_step(&mut frame, operation, PhantomData::<numeric::kind::Extreme_>).is_some();
    finish(frame, done)
}

/// Lua exact `math.min` or `math.max` preserving integer vs float subtypes and ties.
#[inline(always)]
pub(super) fn exact_extreme_row<const K: u8, const SPEC: bool>(mut frame: Places) -> Out {
    let operation = NumberOperation::Extreme(ExtremeOperation {
        destination: DEST,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        maximum: K == EXACT_MAX,
        mode: crate::staged::ArithmeticMode::Exact,
    });
    if !SPEC {
        let mut tagged = frame.with_view(crate::places::TaggedNumbers);
        let done = number_step(&mut tagged, operation, PhantomData::<numeric::kind::Extreme_>).is_some();
        finish(tagged, done)
    } else {
        let done = number_step(&mut frame, operation, PhantomData::<numeric::kind::Extreme_>).is_some();
        finish(frame, done)
    }
}

/// `Math.imul` of the two operands, int32s; a general row proves them first, as the remainder does.
#[inline(always)]
pub(super) fn imul_row<const SPEC: bool>(mut frame: Places) -> Out {
    // A function, not a closure: a closure can't be marked always-inline, and since the frame's places are
    // run-time fields every row of the shard shares it, so LLVM kept it as a call.
    #[inline(always)]
    fn product(frame: &mut Places) -> bool {
        number_step(
            frame,
            NumberOperation::Imul(ImulOperation {
                destination: DEST,
                left: Operand::register(LEFT),
                right: Operand::register(RIGHT),
            }),
            PhantomData::<numeric::kind::Imul_>,
        )
        .is_some()
    }
    let done = if SPEC {
        product(&mut frame)
    } else {
        let ints = frame.prove_ints();
        ints && product(&mut frame)
    };
    finish(frame, done)
}

/// The Math function `K` of the first operand, a double: the staged `NumberOperation::Math`.
#[inline(always)]
pub(super) fn math_row<const K: u8>(mut frame: Places) -> Out {
    let operation = match K {
        FLOOR => FloatUnary::Floor,
        CEIL => FloatUnary::Ceil,
        TRUNC => FloatUnary::Trunc,
        ABS => FloatUnary::Abs,
        ROUND => FloatUnary::Round,
        FROUND => FloatUnary::Fround,
        SIGN => FloatUnary::Sign,
        _ => FloatUnary::Sqrt,
    };
    let done = number_step(
        &mut frame,
        NumberOperation::Math(MathOperation {
            destination: DEST,
            source: Operand::register(LEFT),
            operation,
            mode: crate::staged::ArithmeticMode::Canonical,
        }),
        PhantomData::<numeric::kind::Math_>,
    )
    .is_some();
    finish(frame, done)
}

/// Lua exact `math.{sqrt,floor,ceil,abs}` preserving integer vs float subtypes.
#[inline(always)]
pub(super) fn exact_math_row<const K: u8, const SPEC: bool>(mut frame: Places) -> Out {
    let operation = match K {
        EXACT_FLOOR => FloatUnary::Floor,
        EXACT_CEIL => FloatUnary::Ceil,
        EXACT_ABS => FloatUnary::Abs,
        _ => FloatUnary::Sqrt,
    };
    let step = NumberOperation::Math(MathOperation {
        destination: DEST,
        source: Operand::register(LEFT),
        operation,
        mode: crate::staged::ArithmeticMode::Exact,
    });
    if const { K == EXACT_SQRT || (K == EXACT_ABS && !SPEC) } {
        let mut tagged = frame.with_view(crate::places::TaggedNumbers);
        let done = number_step(&mut tagged, step, PhantomData::<numeric::kind::Math_>).is_some();
        finish(tagged, done)
    } else {
        let done = number_step(&mut frame, step, PhantomData::<numeric::kind::Math_>).is_some();
        finish(frame, done)
    }
}

/// ToUint32 and ToInt32 have the same low bits. The frame already knows
/// which operands are unboxed, so only tagged places need a Number guard.
#[inline(always)]
pub(super) fn leading_zeros_row(mut frame: Places) -> Out {
    let mut stage = bound_stage(&frame.s, 0);
    let bits = if frame.fact(LEFT) == Rep::Int32 {
        frame.read(&mut stage, LEFT)
    } else {
        let Some(number) = frame.number_operand(&mut stage, Operand::register(LEFT), ()) else {
            return Out::Exit(frame.s);
        };
        let Some(bits) = stage.to_int32(number.word(), ()) else {
            return Out::Exit(frame.s);
        };
        bits
    };
    let count = count_leading_zeros(&mut stage, bits);
    frame.write(&mut stage, DEST, count, Rep::Int32);
    finish(frame, true)
}

/// `switch`'s case slot (`NumberOperation::IntCase`): the minimum is the second operand's immediate (hole 2), the maximum hole 3
/// (the planner's `Decoded::hole`). The slot is written to the destination; every value is decided, so the row never leaves.
#[inline(always)]
pub(super) fn int_case_row(mut frame: Places) -> Out {
    let minimum = hole::<HOLE_B>() as u32 as i32;
    let maximum = hole64::<HOLE_FOURTH>() as u32 as i32;
    let count = (i64::from(maximum) - i64::from(minimum) + 1) as u16;
    let operation = NumberOperation::IntCase(IntCaseOperation {
        destination: DEST,
        source: Operand::register(LEFT),
        minimum,
        maximum,
        count,
    });
    let done = number_step(&mut frame, operation, PhantomData::<numeric::kind::IntCase_>).is_some();
    finish(frame, done)
}

/// The Number negation of the first operand, through doubles (`-0` is a double, which an int32
/// zero negates to): the staged `NumberOperation::Unary`.
#[inline(always)]
pub(super) fn neg_row(frame: Places) -> Out {
    unary_neg_row::<true, false>(
        frame,
        crate::staged::numeric::ArithmeticMode::Canonical,
        Domain::Float64,
    )
}

#[inline(always)]
pub(super) fn exact_neg_row<const SPEC: bool>(frame: Places) -> Out {
    let domain = if SPEC { Domain::Int32 } else { Domain::Float64 };
    unary_neg_row::<SPEC, true>(frame, crate::staged::numeric::ArithmeticMode::Exact, domain)
}

#[inline(always)]
fn unary_neg_row<const SPEC: bool, const EXACT: bool>(
    mut frame: Places,
    mode: crate::staged::numeric::ArithmeticMode,
    domain: Domain,
) -> Out {
    let operation = NumberOperation::Unary(UnaryOperation {
        destination: DEST,
        source: Operand::register(LEFT),
        operation: NumberUnary::Negate,
        mode,
        domain,
    });
    if EXACT && !SPEC {
        let mut tagged = frame.with_view(crate::places::TaggedNumbers);
        let done = number_step(&mut tagged, operation, PhantomData::<numeric::kind::Unary_>).is_some();
        finish(tagged, done)
    } else {
        let done = number_step(&mut frame, operation, PhantomData::<numeric::kind::Unary_>).is_some();
        finish(frame, done)
    }
}
