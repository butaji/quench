//! The operators over columns and scalars (`operate`, `apply`): one loop per operator over a
//! chunk's operands, each operator's value the staged Number row's (`binary64_operator`).
use super::*;
use quench_runtime::staged::BinaryClass;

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
    macro_rules! each {
        ($($kind:ident :: $operation:ident),*) => {
            match op {
                $(NodeOp::Number(BinaryClass::$kind($kind::$operation)) => map2(out, a, b, |x, y| row($kind::$operation.binary_operator(), x, y)),)*
                // One loop per relation, its test folded into the loop.
                NodeOp::Number(BinaryClass::Relation(relation)) => match relation {
                    NumberRelation::LessThan => map2(out, a, b, |x, y| compare(NumberRelation::LessThan, x, y)),
                    NumberRelation::LessEqual => map2(out, a, b, |x, y| compare(NumberRelation::LessEqual, x, y)),
                    NumberRelation::GreaterThan => map2(out, a, b, |x, y| compare(NumberRelation::GreaterThan, x, y)),
                    NumberRelation::GreaterEqual => map2(out, a, b, |x, y| compare(NumberRelation::GreaterEqual, x, y)),
                    NumberRelation::Equal => map2(out, a, b, |x, y| compare(NumberRelation::Equal, x, y)),
                    NumberRelation::NotEqual => map2(out, a, b, |x, y| compare(NumberRelation::NotEqual, x, y)),
                },
                NodeOp::Number(
                    BinaryClass::Remainder | BinaryClass::ExactArithmetic(_) | BinaryClass::Other,
                )
                | NodeOp::Load { .. }
                | NodeOp::Iota { .. } => unreachable!("not an operator"),
            }
        };
    }
    type Arithmetic = NumberArithmetic;
    type Bitwise = NumberBitwise;
    each!(
        Arithmetic::Add, Arithmetic::Subtract, Arithmetic::Multiply, Arithmetic::Divide,
        Bitwise::And, Bitwise::Or, Bitwise::Xor,
        Bitwise::ShiftLeft, Bitwise::ShiftRight, Bitwise::ShiftRightUnsigned
    )
}

/// The binary64 value of `operator`'s staged Number row over two Numbers (`binary64_operator`, the
/// interpreter's composition). Every operator a loop kernel names has one.
#[inline(always)]
fn row(operator: u32, a: f64, b: f64) -> f64 {
    quench_runtime::staged::numeric::binary64_operator(operator, a, b)
        .expect("a loop kernel's Number operator has a binary64 row")
}

/// `operation` of two Numbers as the staged Number row computes it.
#[inline(always)]
pub(crate) fn arith(operation: NumberArithmetic, a: f64, b: f64) -> f64 {
    // Each operation's row with its operator a constant: the staged decode of a runtime operator
    // (a chain of comparisons per element) folds away in every arm.
    match operation {
        NumberArithmetic::Add => row(NumberArithmetic::Add.binary_operator(), a, b),
        NumberArithmetic::Subtract => row(NumberArithmetic::Subtract.binary_operator(), a, b),
        NumberArithmetic::Multiply => row(NumberArithmetic::Multiply.binary_operator(), a, b),
        NumberArithmetic::Divide => row(NumberArithmetic::Divide.binary_operator(), a, b),
    }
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
        NodeOp::Number(BinaryClass::Bitwise(operation)) => row(operation.binary_operator(), a, b),
        NodeOp::Number(BinaryClass::Relation(relation)) => compare(relation, a, b),
        NodeOp::Number(
            BinaryClass::Remainder | BinaryClass::ExactArithmetic(_) | BinaryClass::Other,
        )
        | NodeOp::Load { .. }
        | NodeOp::Iota { .. } => {
            unreachable!("loads and iotas are column operations")
        }
    }
}
