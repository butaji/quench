//! The Number's remainder, Math and integer rows: `%`, the Math functions of one Number, `Math.min` and `Math.max`,
//! `Math.imul`, `Math.clz32`, `switch`'s case slot, and the unary `!` and `-`.

use super::*;
use crate::staged::math::FloatUnary;
use crate::staged::numeric::{
    ExtremeOperation, ImulOperation, IntCaseOperation, MathOperation, RemainderOperation,
    UnaryOperation,
};

/// The staged remainder of the row's operands in `domain`; whether it produced its result.
#[inline(always)]
fn remainder(frame: &mut Places, domain: Domain) -> bool {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    staged(
        frame,
        NumberOperation::Remainder(RemainderOperation {
            destination: DEST,
            left,
            right,
            domain,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
            mode: crate::staged::ArithmeticMode::Canonical,
        }),
        Kind::<{ numeric::kind::REMAINDER }>,
    )
    .is_some()
}

/// A remainder row: the int32 remainder where the row speculates int32s or both operands are ints, else the staged
/// Float64 remainder, whose exact integer path (`integral_remainder`) answers integral operands and misses on the rest, so
/// the f64 `fmod` (a call a stencil cannot hold) is never reached from a stencil.
#[inline(always)]
fn remainder_row<const SPEC: bool>(mut frame: Places) -> Out {
    let done = if SPEC {
        remainder(&mut frame, Domain::Int32)
    } else {
        let ints = frame.prove_ints();
        if ints {
            remainder(&mut frame, Domain::Int32)
        } else {
            remainder(&mut frame, Domain::Float64)
        }
    };
    finish(frame, done)
}

/// `Math.min` (`MIN`) or `Math.max` of the two operands, a double.
#[inline(always)]
fn extreme_row<const K: u8>(mut frame: Places) -> Out {
    let operation = NumberOperation::Extreme(ExtremeOperation {
        destination: DEST,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        maximum: K == MAX,
    });
    let done = staged(&mut frame, operation, Kind::<{ numeric::kind::EXTREME }>).is_some();
    finish(frame, done)
}

/// `Math.imul` of the two operands, int32s; a general row proves them first, as the remainder does.
#[inline(always)]
fn imul_row<const SPEC: bool>(mut frame: Places) -> Out {
    // A function, not a closure: a closure can't be marked always-inline, and since the frame's places are
    // run-time fields every row of the shard shares it, so LLVM kept it as a call.
    #[inline(always)]
    fn product(frame: &mut Places) -> bool {
        staged(
            frame,
            NumberOperation::Imul(ImulOperation {
                destination: DEST,
                left: Operand::register(LEFT),
                right: Operand::register(RIGHT),
            }),
            Kind::<{ numeric::kind::IMUL }>,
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
fn math_row<const K: u8>(mut frame: Places) -> Out {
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
    let done = staged(
        &mut frame,
        NumberOperation::Math(MathOperation {
            destination: DEST,
            source: Operand::register(LEFT),
            operation,
        }),
        Kind::<{ numeric::kind::MATH }>,
    )
    .is_some();
    finish(frame, done)
}

/// `Math.clz32` of the first operand, an int32 (0..=32): `staged::math::leading_zeros` of its ToUint32. An int32 is its own bits;
/// a Number whose ToUint32 is exact (`value::exact_uint32`, the one conversion the interpreter's `number_to_u32` also
/// starts from) takes that. Any other word leaves with nothing written, for the interpreter's own conversion.
#[inline(always)]
fn clz32_row(mut frame: Places) -> Out {
    let (mut stage, operand) = (Concrete::from_hole(0), Operand::register(LEFT));
    let uint32 = match frame.int_operand(&mut stage, operand, ()).map(Int32::word) {
        Some(word) => Some(word as u32),
        None => frame
            .number_operand(&mut stage, operand, ())
            .and_then(|bits| crate::value::exact_uint32(f64::from_bits(bits.word()))),
    };
    let Some(uint32) = uint32 else {
        return Out::Exit(frame.s);
    };
    frame.write(
        &mut stage,
        DEST,
        u64::from(crate::staged::math::leading_zeros(uint32)),
        Representation::Int32,
    );
    finish(frame, true)
}

/// `switch`'s case slot (`NumberOperation::IntCase`): the minimum is the second operand's immediate (hole 2), the maximum hole 3
/// (the planner's `Decoded::hole`). The slot is written to the destination; every value is decided, so the row never leaves.
#[inline(always)]
fn int_case_row(mut frame: Places) -> Out {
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
    let done = staged(&mut frame, operation, Kind::<{ numeric::kind::INT_CASE }>).is_some();
    finish(frame, done)
}

/// The Number negation of the first operand, through doubles (`-0` is a double, which an int32
/// zero negates to): the staged `NumberOperation::Unary`.
#[inline(always)]
fn neg_row(mut frame: Places) -> Out {
    let operation = NumberOperation::Unary(UnaryOperation {
        destination: DEST,
        source: Operand::register(LEFT),
        operation: NumberUnary::Negate,
        domain: Domain::Float64,
    });
    let done = staged(&mut frame, operation, Kind::<{ numeric::kind::UNARY }>).is_some();
    finish(frame, done)
}

/// The unary rows: logical and Number negation.
#[inline(always)]
fn unary_row<const K: u8>(frame: Places) -> Out {
    match K {
        NOT => not_row(frame),
        _ => neg_row(frame),
    }
}

/// The Math, remainder, extreme, integer and unary rows; the rest of the Number kinds fall to `control_run`.
#[inline(always)]
pub(super) fn math_run<const K: u8, const D: u8, const A: u8, const B: u8, const SPEC: bool>(
    frame: Places,
) -> Out {
    match K {
        REM => remainder_row::<SPEC>(frame),
        MATH_FIRST..=MATH_LAST => math_row::<K>(frame),
        MIN | MAX => extreme_row::<K>(frame),
        IMUL => imul_row::<SPEC>(frame),
        CLZ32 => clz32_row(frame),
        INT_CASE => int_case_row(frame),
        NOT | NEG => unary_row::<K>(frame),
        _ => control_run::<K, D, A, B>(frame),
    }
}
