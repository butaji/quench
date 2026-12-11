//! Classes of numbers a slot holds only numbers of, each within the next: positive (+inf
//! included), nonnegative, and ordered (any but NaN). A number key known ordered is a property
//! key (`emit/store.rs`). The classes are sound under IEEE overflow: a product of positives,
//! or a sum of nonnegatives, may reach +inf but never NaN.

use super::{fixpoint, Source};
use crate::ast::{BinOp, Expr, UnOp};
use crate::bitset::BitSet;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Positive,
    NonNegative,
    Ordered,
}

/// The classes, innermost first.
const CLASSES: [Class; 3] = [Class::Positive, Class::NonNegative, Class::Ordered];

/// Per class, in `CLASSES` order: the slots holding only numbers of it.
pub(super) struct Classes(Vec<BitSet>);

impl Classes {
    /// Each class's greatest fixpoint, given the classes within it.
    pub(super) fn analyze(sources: &[Vec<Source>]) -> Self {
        let mut sets = Vec::with_capacity(CLASSES.len());
        for class in CLASSES {
            let set = fixpoint(
                sources,
                |own, e| holds(class, &sets, own, e),
                |own, start, step| counter_holds(class, &sets, own, start, step),
            );
            sets.push(set);
        }
        Classes(sets)
    }

    pub(super) fn is_ordered(&self, expr: &Expr) -> bool {
        let (own, inner) = self.0.split_last().expect("every class is analyzed");
        holds(Class::Ordered, inner, own, expr)
    }

    pub(super) fn is_non_negative(&self, expr: &Expr) -> bool {
        holds(Class::NonNegative, &self.0[..1], &self.0[1], expr)
    }
}

/// A numeric `for` counter is never NaN; it is positive or nonnegative when its start and
/// step (1 when absent) are, for it is their sum.
fn counter_holds(class: Class, inner: &[BitSet], own: &BitSet, start: &Expr, step: Option<&Expr>) -> bool {
    class == Class::Ordered || [Some(start), step].into_iter().flatten().all(|e| holds(class, inner, own, e))
}

/// Whether `expr` is of `class`, given the slots of the classes within it (`inner`) and of
/// its own (`own`): it is of a class within, or of this one by its own rule.
fn holds(class: Class, inner: &[BitSet], own: &BitSet, expr: &Expr) -> bool {
    let within = inner.split_last().is_some_and(|(set, rest)| holds(CLASSES[rest.len()], rest, set, expr));
    within || rule(class, expr, own, |e| holds(class, inner, own, e))
}

/// The rule of `class` for `expr`, its operands judged by `operand`.
fn rule(class: Class, expr: &Expr, own: &BitSet, operand: impl Fn(&Expr) -> bool) -> bool {
    match (class, expr) {
        (_, Expr::Local(var)) => own.get(var.slot as usize),
        (_, Expr::Paren(e)) => operand(e),
        (Class::Positive, Expr::Num(value)) => *value > 0.0,
        (Class::NonNegative, Expr::Num(value)) => *value >= 0.0,
        (Class::Positive, Expr::Binary(BinOp::Mul, left, right)) | (Class::Positive | Class::NonNegative, Expr::Binary(BinOp::Add, left, right)) => {
            operand(left) && operand(right)
        }
        (Class::NonNegative, Expr::Unary(UnOp::Len, _)) => true,
        (Class::Ordered, _) => ordered(expr, operand),
        _ => false,
    }
}

/// An ordered number plus or minus a finite constant is ordered; so is its negation, and a
/// bitwise result.
fn ordered(expr: &Expr, operand: impl Fn(&Expr) -> bool) -> bool {
    let finite = |e: &Expr| matches!(e, Expr::Num(value) if value.is_finite());
    match expr {
        Expr::Num(_) | Expr::Unary(UnOp::BNot, _) => true,
        Expr::Unary(UnOp::Neg, e) => operand(e),
        Expr::Binary(BinOp::Add | BinOp::Sub, left, right) => finite(left) && operand(right) || finite(right) && operand(left),
        Expr::Binary(op, ..) => matches!(op, BinOp::BAnd | BinOp::BOr | BinOp::BXor | BinOp::Shl | BinOp::Shr),
        _ => false,
    }
}
