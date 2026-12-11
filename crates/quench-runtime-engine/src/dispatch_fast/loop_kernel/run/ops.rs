//! The operators over columns and scalars (`operate`, `apply`): one loop per operator over a
//! chunk's operands, with the int32 and binary64 forms of each operation.
use super::*;

/// One f64 operand of a column operation.
#[derive(Clone, Copy)]
pub(super) enum Column<'a> {
    Col(&'a [f64]),
    Scalar(f64),
}

#[inline(always)]
fn map2(out: &mut [f64], a: Column, b: Column, f: impl Fn(f64, f64) -> f64) {
    match (a, b) {
        (Column::Col(x), Column::Col(y)) => out
            .iter_mut()
            .zip(x)
            .zip(y)
            .for_each(|((o, &x), &y)| *o = f(x, y)),
        (Column::Col(x), Column::Scalar(y)) => {
            out.iter_mut().zip(x).for_each(|(o, &x)| *o = f(x, y))
        }
        (Column::Scalar(x), Column::Col(y)) => {
            out.iter_mut().zip(y).for_each(|(o, &y)| *o = f(x, y))
        }
        (Column::Scalar(x), Column::Scalar(y)) => out.fill(f(x, y)),
    }
}

/// `op` over two column operands, one loop per operator.
pub(super) fn operate(op: NodeOp, out: &mut [f64], a: Column, b: Column) {
    use quench_runtime::staged::BinaryClass;
    if let NodeOp::Number(BinaryClass::Bitwise(operation)) = op {
        if bits_column(operation, out, a, b) {
            return;
        }
    }
    macro_rules! each {
        ($($kind:ident :: $operation:ident => $f:ident),*) => {
            match op {
                $(NodeOp::Number(BinaryClass::$kind($kind::$operation)) => map2(out, a, b, |x, y| $f($kind::$operation, x, y)),)*
                // One loop per relation, its test folded into the loop.
                NodeOp::Number(BinaryClass::Relation(relation)) => match relation {
                    NumberRelation::LessThan => map2(out, a, b, |x, y| compare(NumberRelation::LessThan, x, y)),
                    NumberRelation::LessEqual => map2(out, a, b, |x, y| compare(NumberRelation::LessEqual, x, y)),
                    NumberRelation::GreaterThan => map2(out, a, b, |x, y| compare(NumberRelation::GreaterThan, x, y)),
                    NumberRelation::GreaterEqual => map2(out, a, b, |x, y| compare(NumberRelation::GreaterEqual, x, y)),
                    NumberRelation::Equal => map2(out, a, b, |x, y| compare(NumberRelation::Equal, x, y)),
                    NumberRelation::NotEqual => map2(out, a, b, |x, y| compare(NumberRelation::NotEqual, x, y)),
                },
                NodeOp::Number(BinaryClass::Remainder | BinaryClass::Other)
                | NodeOp::Load { .. }
                | NodeOp::Iota { .. } => unreachable!("not an operator"),
            }
        };
    }
    type Arithmetic = NumberArithmetic;
    type Bitwise = NumberBitwise;
    each!(
        Arithmetic::Add => arith, Arithmetic::Subtract => arith, Arithmetic::Multiply => arith, Arithmetic::Divide => arith,
        Bitwise::And => bits, Bitwise::Or => bits, Bitwise::Xor => bits,
        Bitwise::ShiftLeft => bits, Bitwise::ShiftRight => bits, Bitwise::ShiftRightUnsigned => bits
    )
}

/// The int32 words of a column operand into `words` (a scalar's once): `false` where one is no
/// int32 Number (the per-element row then converts it). Branch-free, so the loop vectorizes.
fn column_words<'a>(column: Column, words: &'a mut [i32]) -> Option<Result<i32, &'a [i32]>> {
    const MAGIC: f64 = 6755399441055744.0;
    const LIMIT: f64 = 2251799813685248.0;
    match column {
        Column::Scalar(x) => exact_int32(x).map(Ok),
        Column::Col(xs) => {
            // A column whose first element is no int32 (a quotient) rarely has only int32s: the
            // per-element row takes it without a wasted pass.
            if xs.first().is_some_and(|&x| exact_int32(x).is_none()) {
                return None;
            }
            let mut exact = true;
            for (o, &x) in words.iter_mut().zip(xs) {
                let shifted = x + MAGIC;
                *o = shifted.to_bits() as u32 as i32;
                exact &= (shifted - MAGIC == x) & (x.abs() < LIMIT);
            }
            exact.then_some(Err(&words[..xs.len()]))
        }
    }
}

/// A bitwise column whose operands are int32 Numbers, on int32 words: `false` (nothing written)
/// where an operand element is another Number.
fn bits_column(operation: NumberBitwise, out: &mut [f64], a: Column, b: Column) -> bool {
    let (mut left, mut right) = ([0i32; CHUNK], [0i32; CHUNK]);
    let len = out.len();
    let Some(a) = column_words(a, &mut left[..len]) else {
        return false;
    };
    let Some(b) = column_words(b, &mut right[..len]) else {
        return false;
    };
    let unsigned = operation == NumberBitwise::ShiftRightUnsigned;
    macro_rules! words {
        ($f:expr) => {{
            let f = $f;
            match (a, b) {
                (Err(l), Err(r)) => out
                    .iter_mut()
                    .zip(l)
                    .zip(r)
                    .for_each(|((o, &l), &r)| *o = f(l, r)),
                (Err(l), Ok(r)) => out.iter_mut().zip(l).for_each(|(o, &l)| *o = f(l, r)),
                (Ok(l), Err(r)) => out.iter_mut().zip(r).for_each(|(o, &r)| *o = f(l, r)),
                (Ok(l), Ok(r)) => out.fill(f(l, r)),
            }
        }};
    }
    match operation {
        NumberBitwise::And => words!(|l: i32, r: i32| f64::from(l & r)),
        NumberBitwise::Or => words!(|l: i32, r: i32| f64::from(l | r)),
        NumberBitwise::Xor => words!(|l: i32, r: i32| f64::from(l ^ r)),
        _ if unsigned => words!(|l: i32, r: i32| f64::from(
            quench_runtime::vm::operations::int32_bitwise_bits(operation, l, r) as u32
        )),
        _ => words!(|l: i32, r: i32| f64::from(
            quench_runtime::vm::operations::int32_bitwise_bits(operation, l, r)
        )),
    }
    true
}

/// `operation` of two Numbers as the staged Number row computes it: the interpreter's stage
/// (`Concrete`) runs `NumericStage::float_arithmetic` on the binary64 words.
#[inline(always)]
pub(crate) fn arith(operation: NumberArithmetic, a: f64, b: f64) -> f64 {
    let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
    f64::from_bits(quench_runtime::staged::NumericStage::float_arithmetic(
        &mut stage,
        operation,
        a.to_bits(),
        b.to_bits(),
    ))
}

/// `operation` of two Numbers as the staged bitwise row computes it: both operands' ToInt32 (the
/// interpreter's stage), the int32 bitwise word, then its Number (unsigned for a zero-fill shift).
#[inline(always)]
fn bits(operation: NumberBitwise, a: f64, b: f64) -> f64 {
    use quench_runtime::staged::NumericStage;
    // Two int32s (almost every bitwise operand: an int32 constant, an induction, another bitwise
    // result) are their own ToInt32: the operation runs on them as is.
    if let (Some(left), Some(right)) = (exact_int32(a), exact_int32(b)) {
        let word = quench_runtime::vm::operations::int32_bitwise_bits(operation, left, right);
        // A zero-fill shift's Number is its unsigned bits.
        return if operation == NumberBitwise::ShiftRightUnsigned {
            f64::from(word as u32)
        } else {
            f64::from(word)
        };
    }
    let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
    let left = NumericStage::to_int32(&mut stage, a.to_bits(), ())
        .expect("the interpreter stage converts every Number");
    let right = NumericStage::to_int32(&mut stage, b.to_bits(), ())
        .expect("the interpreter stage converts every Number");
    let word = NumericStage::int_bitwise(&mut stage, operation, left, right);
    f64::from_bits(if operation == NumberBitwise::ShiftRightUnsigned {
        NumericStage::u32_to_f64(&mut stage, word)
    } else {
        NumericStage::i32_to_f64(&mut stage, word)
    })
}

/// The int32 a Number that is a safe integer wraps to (its ToInt32), `None` for any other Number
/// (`operations::safe_integer`, the one rule; `-0` as `0`).
#[inline(always)]
pub(crate) fn exact_int32(x: f64) -> Option<i32> {
    quench_runtime::vm::operations::safe_integer(x).map(|integer| integer as i32)
}

/// `relation` of two Numbers as 1 or 0, as the staged relation row decides it (a NaN operand
/// fails every relation but `!=`).
#[inline(always)]
fn compare(relation: NumberRelation, a: f64, b: f64) -> f64 {
    let mut stage = quench_runtime::vm::operations::PartialOrderStage;
    if relation.apply(&mut stage, a, b) {
        1.0
    } else {
        0.0
    }
}

#[inline(always)]
pub(crate) fn apply(op: NodeOp, a: f64, b: f64) -> f64 {
    use quench_runtime::staged::BinaryClass;
    match op {
        NodeOp::Number(BinaryClass::Arithmetic(operation)) => arith(operation, a, b),
        NodeOp::Number(BinaryClass::Bitwise(operation)) => bits(operation, a, b),
        NodeOp::Number(BinaryClass::Relation(relation)) => compare(relation, a, b),
        NodeOp::Number(BinaryClass::Remainder | BinaryClass::Other)
        | NodeOp::Load { .. }
        | NodeOp::Iota { .. } => {
            unreachable!("loads and iotas are column operations")
        }
    }
}
