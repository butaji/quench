//! The `switch` row: the case slot of a value over a dense run of int labels.

use super::super::{Int32, value};
use super::*;

/// The case slot of `source` in a `switch` over the dense int labels `minimum..=maximum` (`count` slots). A value
/// is its own label's slot where it is an int32 or an integral double in the run; every other value (a string,
/// an object, a fraction) takes `count`, the default.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn int_case<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: IntCaseOperation,
) -> Step<S::Word, F::Control> {
    // An int32 the frame holds is its own integral value: only the label range decides its slot.
    if let Some(value) = frame.held_int(stage, op.source).map(Int32::word) {
        let slot = int_slot(stage, value, (op.minimum, op.maximum), op.count, None);
        return define_int(stage, frame, op.destination, slot);
    }
    let Some(tagged) = frame.operand_word(stage, op.source) else {
        return Step::Unresolved;
    };
    let Some(slot) = tagged_case_slot(stage, frame, op, tagged) else {
        return Step::Unresolved;
    };
    // The int's word as the frame holds an int (`int_result`: the interpreter's tagged int), as `typeof_index` defines its.
    define_int(stage, frame, op.destination, slot)
}

/// The case slot of a `tagged` word the frame holds no int for: an int32's own value is its label's slot, and
/// any other word is read as the double it holds (`int_case_double`). An int32 is its own value: the int32 tag
/// alone decides, and no float work runs for it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn tagged_case_slot<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &F,
    op: IntCaseOperation,
    tagged: S::Word,
) -> Option<S::Word> {
    let int_tag = value::is_kind(stage, tagged, value::Kind::Int32);
    let miss = frame.miss();
    stage.choose_leaving(
        int_tag,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let value = stage.narrow(tagged);
            Some(int_slot(
                stage,
                value,
                (op.minimum, op.maximum),
                op.count,
                None,
            ))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| int_case_double(stage, tagged, (op.minimum, op.maximum), op.count, miss),
    )
}

/// The case slot of a tagged word read as a double: its own label's slot where it is integral and in the label run,
/// else `count`. `None` where ToInt32 leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int_case_double<S: NumericStage>(
    stage: &mut S,
    tagged: S::Word,
    (minimum, maximum): (i32, i32),
    count: u16,
    miss: S::Miss,
) -> Option<S::Word> {
    let double_tag = value::is_kind(stage, tagged, value::Kind::Double);
    let number = stage.f64_from_bits(tagged);
    let truncated = stage.float_unary(super::super::math::FloatUnary::Trunc, number);
    let exact = stage.relation(NumberRelation::Equal, Domain::Float64, truncated, number);
    let lowest = stage.f64_constant(f64::from(i32::MIN));
    let highest = stage.f64_constant(f64::from(i32::MAX));
    let above = stage.relation(
        NumberRelation::GreaterEqual,
        Domain::Float64,
        truncated,
        lowest,
    );
    let below = stage.relation(
        NumberRelation::LessEqual,
        Domain::Float64,
        truncated,
        highest,
    );
    let integral = stage.both(exact, above);
    let integral = stage.both(integral, below);
    let integral = stage.both(integral, double_tag);
    let value = stage.to_int32(number, miss)?;
    Some(int_slot(
        stage,
        value,
        (minimum, maximum),
        count,
        Some(integral),
    ))
}

/// The case slot of the int32 `value` among the labels from `minimum` to `maximum`: its offset
/// from `minimum` inside them (and where `integral` holds, the operand being that int), else `count`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int_slot<S: NumericStage>(
    stage: &mut S,
    value: S::Word,
    (minimum, maximum): (i32, i32),
    count: u16,
    integral: Option<S::Cond>,
) -> S::Word {
    let low = stage.i32_constant(minimum);
    let high = stage.i32_constant(maximum);
    let from_low = stage.relation(NumberRelation::GreaterEqual, Domain::Int32, value, low);
    let to_high = stage.relation(NumberRelation::LessEqual, Domain::Int32, value, high);
    let inside = match integral {
        Some(integral) => stage.both(integral, from_low),
        None => from_low,
    };
    let inside = stage.both(inside, to_high);
    let (offset, _) = stage.int_arithmetic(NumberArithmetic::Subtract, value, low);
    let fallback = stage.i32_constant(i32::from(count));
    stage.select(inside, offset, fallback)
}
