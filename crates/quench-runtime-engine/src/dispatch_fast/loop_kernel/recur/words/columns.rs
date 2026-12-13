//! The int32 lanes of word DAG nodes and the word loops that compute each node over them.
use super::super::super::run::safe_int32;
use super::*;

/// The int32 words of an operand over a chunk: a column, or one broadcast word.
#[derive(Clone, Copy)]
pub(super) enum Lane<'a> {
    Words(&'a [i32]),
    Const(i32),
}

/// A word node's operand over the chunk and its range: an earlier word node's words, a scalar's
/// broadcast word, or a column's words converted into `buffer`. With `exact`, `None` where the
/// operand is no exact int32 (a -0, a fraction, a word past int32); otherwise its ToInt32.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn lane<'a>(
    source: Source,
    exact: bool,
    scalars: &[f64],
    scratch: &[f64],
    earlier: &'a [i32],
    ranges: &[Range],
    len: usize,
    buffer: &'a mut [i32],
) -> Option<(Range, Lane<'a>)> {
    match source {
        Source::Word(at) => {
            let range = ranges[at];
            if exact && !within_int32(range) {
                return None;
            }
            Some((range, Lane::Words(&earlier[at * CHUNK..][..len])))
        }
        Source::Scalar(slot) => scalar_lane(scalars[usize::from(slot)], exact),
        Source::Column(n) => column_lane(
            &scratch[usize::from(n) * CHUNK..][..len],
            &mut buffer[..len],
            exact,
        ),
    }
}

/// A scalar operand's range and broadcast word (`lane`): with `exact`, only one that is an exact
/// int32 (`exact_int32` wraps any safe integer, so only one equal to its word qualifies).
#[inline(always)]
fn scalar_lane<'a>(x: f64, exact: bool) -> Option<(Range, Lane<'a>)> {
    match safe_int32(x) {
        Some(word) if f64::from(word) == x && !(x == 0.0 && x.is_sign_negative()) => {
            Some(((i64::from(word), i64::from(word)), Lane::Const(word)))
        }
        _ if exact => None,
        _ => Some((INT32, Lane::Const(int32_word(x)))),
    }
}

/// A column's words into `buffer` and their range (`lane`): each element's exact int32, or with
/// `exact` `None` where one is no exact int32, otherwise its ToInt32.
#[inline(always)]
fn column_lane<'a>(
    column: &[f64],
    buffer: &'a mut [i32],
    exact: bool,
) -> Option<(Range, Lane<'a>)> {
    let mut all = true;
    for (o, &x) in buffer.iter_mut().zip(column) {
        let word = safe_int32(x).unwrap_or(0);
        all &= (f64::from(word) == x) & !(x == 0.0 && x.is_sign_negative());
        *o = word;
    }
    if !all {
        if exact {
            return None;
        }
        for (o, &x) in buffer.iter_mut().zip(column) {
            *o = int32_word(x);
        }
    }
    Some((INT32, Lane::Words(buffer)))
}

/// The words of an iota over the chunk into `target`, from its induction `slot`, and their range
/// (`Words::eval`).
#[inline(always)]
pub(super) fn iota_column(iotas: Iotas, slot: u8, len: usize, target: &mut [i32]) -> Range {
    let (first, step) = (
        iotas.firsts[usize::from(slot)],
        iotas.steps[usize::from(slot)],
    );
    let start = first + step * iotas.done as i64;
    let end = start + step * (len as i64 - 1).max(0);
    let (mut x, step) = (start as i32, step as i32);
    for o in target.iter_mut() {
        *o = x;
        x = quench_runtime::staged::int_math::int_add(x, step);
    }
    (start.min(end), start.max(end))
}

/// A word node's words: its operation on two lanes, one loop per operation and operand form.
#[inline(always)]
pub(super) fn word_column(op: NodeOp, out: &mut [i32], a: Lane, b: Lane) {
    use quench_runtime::staged::BinaryClass;
    match op {
        NodeOp::Number(BinaryClass::Bitwise(op)) => bits_column(op, out, a, b),
        NodeOp::Number(BinaryClass::Relation(relation)) => relation_column(relation, out, a, b),
        NodeOp::Number(BinaryClass::Arithmetic(op)) => arith_column(op, out, a, b),
        NodeOp::Iota { .. }
        | NodeOp::Load { .. }
        | NodeOp::Number(
            BinaryClass::Remainder | BinaryClass::ExactArithmetic(_) | BinaryClass::Other,
        ) => {
            unreachable!("not a word operator")
        }
    }
}

/// The words of a bitwise node over two lanes (`word_column`).
#[inline(always)]
fn bits_column(op: NumberBitwise, out: &mut [i32], a: Lane, b: Lane) {
    match op {
        NumberBitwise::And => map_lanes(out, a, b, |x, y| x & y),
        NumberBitwise::Or => map_lanes(out, a, b, |x, y| x | y),
        NumberBitwise::Xor => map_lanes(out, a, b, |x, y| x ^ y),
        NumberBitwise::ShiftLeft => map_lanes(out, a, b, |x, y| {
            int32_bitwise_bits(NumberBitwise::ShiftLeft, x, y)
        }),
        NumberBitwise::ShiftRight => map_lanes(out, a, b, |x, y| {
            int32_bitwise_bits(NumberBitwise::ShiftRight, x, y)
        }),
        NumberBitwise::ShiftRightUnsigned => map_lanes(out, a, b, |x, y| {
            int32_bitwise_bits(NumberBitwise::ShiftRightUnsigned, x, y)
        }),
    }
}

/// The 0/1 words of a relational node over two lanes (`word_column`).
#[inline(always)]
fn relation_column(relation: NumberRelation, out: &mut [i32], a: Lane, b: Lane) {
    macro_rules! relation {
        ($relation:expr) => {
            map_lanes(out, a, b, |x, y| {
                i32::from($relation.apply(&mut PartialOrderStage, x, y))
            })
        };
    }
    match relation {
        NumberRelation::LessThan => relation!(NumberRelation::LessThan),
        NumberRelation::LessEqual => relation!(NumberRelation::LessEqual),
        NumberRelation::GreaterThan => relation!(NumberRelation::GreaterThan),
        NumberRelation::GreaterEqual => relation!(NumberRelation::GreaterEqual),
        NumberRelation::Equal => relation!(NumberRelation::Equal),
        NumberRelation::NotEqual => relation!(NumberRelation::NotEqual),
    }
}

/// The words of an arithmetic node over two lanes (`word_column`).
#[inline(always)]
fn arith_column(op: NumberArithmetic, out: &mut [i32], a: Lane, b: Lane) {
    match op {
        // The ranges proved every sum, difference and product an int32: no word wraps.
        NumberArithmetic::Add => map_lanes(out, a, b, quench_runtime::staged::int_math::int_add),
        NumberArithmetic::Subtract => {
            map_lanes(out, a, b, quench_runtime::staged::int_math::int_subtract)
        }
        NumberArithmetic::Multiply => {
            map_lanes(out, a, b, quench_runtime::staged::int_math::int_multiply)
        }
        NumberArithmetic::Divide => unreachable!("no word node divides"),
    }
}

/// Applies `f` lane-wise to two lanes into `out`, one loop per operand form (`word_column`).
#[inline(always)]
fn map_lanes(out: &mut [i32], a: Lane, b: Lane, f: impl Fn(i32, i32) -> i32) {
    match (a, b) {
        (Lane::Words(x), Lane::Words(y)) => out
            .iter_mut()
            .zip(x)
            .zip(y)
            .for_each(|((o, &x), &y)| *o = f(x, y)),
        (Lane::Words(x), Lane::Const(y)) => out.iter_mut().zip(x).for_each(|(o, &x)| *o = f(x, y)),
        (Lane::Const(x), Lane::Words(y)) => out.iter_mut().zip(y).for_each(|(o, &y)| *o = f(x, y)),
        (Lane::Const(x), Lane::Const(y)) => out.fill(f(x, y)),
    }
}
