//! The row families of the opcode table. One `row_family!` declaration names the opcode a family's rows run, the
//! effects every row of the family has, the cost kind that prices one of its rows, and the operations it covers, each
//! with the oracle its row must agree with (`law`). The operations themselves are the enums that
//! `vm/operations/number_rows/operator_families.rs` declares once; `opcode_rows.rs` takes a family's effects as its
//! opcodes' effects, and the tier-homomorphism tests take their rows and oracles from `law`.

use super::Op;
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation, NumberUnary};
use quench_rows::Effects;
use quench_rows::cost::CostKind;

/// A family of rows: the opcode they run, the effects they have, the cost kind that prices one of them, and the
/// operations they cover, each paired with the oracle of its operation. `K` is the family's enum, or `u32` for a
/// family whose codes are plain numbers (`INC_DEC`).
pub struct RowFamily<K: 'static, O: 'static> {
    pub op: Op,
    pub effects: Effects,
    pub cost: CostKind,
    pub law: &'static [(K, O)],
}

/// The `IncDec` operator code of an increment; the `decrement` flag of the row is `DECREMENT`.
const INCREMENT: u32 = 0;
/// The `IncDec` operator code of a decrement.
pub const DECREMENT: u32 = 1;

/// Declares one row family as a constant of the `RowFamily` type: the opcode, the effects, the cost kind, the key
/// type, the oracle type, and one `operation => oracle` pair per operation the family covers. It also emits the
/// family's law tests (`laws`, a test-only module): every kind's staged row and evaluator agree with its oracle on
/// the edge samples, and a guarded row has the union of its guard's and its row's effects.
macro_rules! row_family {
    ($family:ident ($laws:ident): $op:ident, effects $effects:expr, cost $cost:ident, key $key:ty, oracle $oracle:ty;
        $($operation:expr => $law:expr),+ $(,)?) => {
        pub const $family: RowFamily<$key, $oracle> = RowFamily {
            op: Op::$op,
            effects: $effects,
            cost: CostKind::$cost,
            law: &[$(($operation, $law)),+],
        };

        #[cfg(test)]
        mod $laws {
            #[test]
            fn every_kind_agrees_with_its_oracle_on_the_samples() {
                super::check_kinds(super::$family.law);
            }

            #[test]
            fn a_guarded_row_has_the_union_of_its_guard_and_row_effects() {
                super::check_guarded(&super::$family);
            }
        }
    };
}

/// The effects of every row that reads a value which may need guest code to coerce, and allocates its result.
const VALUE_EFFECTS: Effects = Effects::READS_HEAP
    .union(Effects::MAY_THROW)
    .union(Effects::CALLS_JS)
    .union(Effects::ALLOCATES);

row_family! {
    BINARY_ARITHMETIC (binary_arithmetic_laws): Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberArithmetic, oracle fn(f64, f64) -> f64;
    NumberArithmetic::Add => |left, right| left + right,
    NumberArithmetic::Subtract => |left, right| left - right,
    NumberArithmetic::Multiply => |left, right| left * right,
    NumberArithmetic::Divide => |left, right| left / right,
}

row_family! {
    BINARY_RELATION (binary_relation_laws): Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberRelation, oracle fn(f64, f64) -> bool;
    NumberRelation::Equal => |left, right| left == right,
    NumberRelation::NotEqual => |left, right| left != right,
    NumberRelation::LessThan => |left, right| left < right,
    NumberRelation::LessEqual => |left, right| left <= right,
    NumberRelation::GreaterThan => |left, right| left > right,
    NumberRelation::GreaterEqual => |left, right| left >= right,
}

row_family! {
    BINARY_BITWISE (binary_bitwise_laws): Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberBitwise, oracle fn(i32, i32) -> i32;
    NumberBitwise::And => |left, right| left & right,
    NumberBitwise::Or => |left, right| left | right,
    NumberBitwise::Xor => |left, right| left ^ right,
    NumberBitwise::ShiftLeft => |left, right| left.wrapping_shl(right as u32 & 31),
    NumberBitwise::ShiftRight => |left, right| left >> (right as u32 & 31),
    NumberBitwise::ShiftRightUnsigned => |left, right| ((left as u32) >> (right as u32 & 31)) as i32,
}

row_family! {
    UNARY (unary_laws): Unary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberUnary, oracle fn(f64) -> f64;
    NumberUnary::Plus => |value| value,
    NumberUnary::Negate => |value| -value,
}

row_family! {
    INC_DEC (inc_dec_laws): IncDec, effects VALUE_EFFECTS, cost InterpPerBytecode, key u32, oracle fn(f64) -> f64;
    INCREMENT => |value| value + 1.0,
    DECREMENT => |value| value - 1.0,
}

/// Whether two effect sets are the same set.
const fn same_effects(left: Effects, right: Effects) -> bool {
    left.bits() == right.bits()
}

/// The three binary families run the one `Binary` opcode, which the opcode table takes the arithmetic family's
/// effects for. These checks keep every binary family to that effect and that opcode, at compile time.
const _: () = {
    assert!(BINARY_RELATION.op as u16 == Op::Binary as u16);
    assert!(BINARY_BITWISE.op as u16 == Op::Binary as u16);
    assert!(same_effects(BINARY_ARITHMETIC.effects, BINARY_RELATION.effects));
    assert!(same_effects(BINARY_ARITHMETIC.effects, BINARY_BITWISE.effects));
    assert!(BINARY_RELATION.cost as u8 == BINARY_ARITHMETIC.cost as u8);
    assert!(BINARY_BITWISE.cost as u8 == BINARY_ARITHMETIC.cost as u8);
};

#[cfg(test)]
use crate::staged::numeric::tests::{
    NumberWord, concrete_arithmetic, concrete_bitwise, concrete_increment, concrete_relation, concrete_unary,
};
#[cfg(test)]
use crate::staged::numeric::{Domain, Overflow};
#[cfg(test)]
use crate::vm::operations::{I32BitwiseStage, NumberF64Stage, PartialOrderStage};
#[cfg(test)]
use quench_rows::samples::{EDGE_NUMBERS, to_int32};
#[cfg(test)]
use quench_rows::{Combinator, Cost, RowRef, RowTable};

/// What the family laws ask of one kind: the operands its row takes for a sample pair, its staged row's result on
/// Concrete, and its evaluator's result (`apply`), `None` for a kind with no evaluator. Every result is a Number (a
/// predicate is 1 or 0), so each check compares one type.
#[cfg(test)]
trait LawKind: Copy + std::fmt::Debug {
    fn operands(self, left: f64, right: f64) -> (f64, f64) {
        (left, right)
    }
    fn staged(self, left: f64, right: f64) -> Option<f64>;
    fn applied(self, left: f64, right: f64) -> Option<f64>;
}

/// A family's oracle, the operation the law states over the operands its kind takes, as a Number.
#[cfg(test)]
trait LawOracle: Copy {
    fn evaluate(self, left: f64, right: f64) -> f64;
}

#[cfg(test)]
impl LawOracle for fn(f64, f64) -> f64 {
    fn evaluate(self, left: f64, right: f64) -> f64 {
        self(left, right)
    }
}

#[cfg(test)]
impl LawOracle for fn(f64, f64) -> bool {
    fn evaluate(self, left: f64, right: f64) -> f64 {
        f64::from(u8::from(self(left, right)))
    }
}

#[cfg(test)]
impl LawOracle for fn(i32, i32) -> i32 {
    fn evaluate(self, left: f64, right: f64) -> f64 {
        f64::from(self(left as i32, right as i32))
    }
}

#[cfg(test)]
impl LawOracle for fn(f64) -> f64 {
    fn evaluate(self, left: f64, _right: f64) -> f64 {
        self(left)
    }
}

/// The Number a staged word holds, as `f64` (an int32 is exact in it).
#[cfg(test)]
fn word_number(word: NumberWord) -> f64 {
    match word {
        NumberWord::Int(value) => f64::from(value),
        NumberWord::Float(value) => value,
    }
}

/// Two Numbers agree when they are the same binary64: every NaN equals every NaN, and `-0` is not `0`.
#[cfg(test)]
fn same_number(expected: f64, actual: f64) -> bool {
    (expected.is_nan() && actual.is_nan()) || expected.to_bits() == actual.to_bits()
}

#[cfg(test)]
impl LawKind for NumberArithmetic {
    fn staged(self, left: f64, right: f64) -> Option<f64> {
        let (left, right) = (NumberWord::Float(left), NumberWord::Float(right));
        concrete_arithmetic(left, right, self, Domain::Float64, Overflow::Exit).map(word_number)
    }
    fn applied(self, left: f64, right: f64) -> Option<f64> {
        Some(self.apply(&mut NumberF64Stage, left, right))
    }
}

#[cfg(test)]
impl LawKind for NumberRelation {
    fn staged(self, left: f64, right: f64) -> Option<f64> {
        let (left, right) = (NumberWord::Float(left), NumberWord::Float(right));
        Some(f64::from(u8::from(concrete_relation(left, right, self, Domain::Float64))))
    }
    fn applied(self, left: f64, right: f64) -> Option<f64> {
        Some(f64::from(u8::from(self.apply(&mut PartialOrderStage, left, right))))
    }
}

#[cfg(test)]
impl LawKind for NumberBitwise {
    fn operands(self, left: f64, right: f64) -> (f64, f64) {
        (f64::from(to_int32(left)), f64::from(to_int32(right)))
    }
    fn staged(self, left: f64, right: f64) -> Option<f64> {
        let (left, right) = (NumberWord::Int(left as i32), NumberWord::Int(right as i32));
        concrete_bitwise(left, right, self).map(word_number)
    }
    fn applied(self, left: f64, right: f64) -> Option<f64> {
        Some(f64::from(self.apply(&mut I32BitwiseStage, left as i32, right as i32)))
    }
}

#[cfg(test)]
impl LawKind for NumberUnary {
    fn staged(self, left: f64, _right: f64) -> Option<f64> {
        concrete_unary(NumberWord::Float(left), self).map(word_number)
    }
    fn applied(self, left: f64, _right: f64) -> Option<f64> {
        Some(self.apply(&mut NumberF64Stage, left))
    }
}

/// An `IncDec` code: the operand is ToInt32 of the sample, the result widens past the int32 range rather than leaving,
/// and the family has no evaluator of its own (`applied` is `None`).
#[cfg(test)]
impl LawKind for u32 {
    fn operands(self, left: f64, right: f64) -> (f64, f64) {
        (f64::from(to_int32(left)), right)
    }
    fn staged(self, left: f64, _right: f64) -> Option<f64> {
        concrete_increment(to_int32(left), self == DECREMENT, Overflow::Widen).map(word_number)
    }
    fn applied(self, _left: f64, _right: f64) -> Option<f64> {
        None
    }
}

/// Checks every kind of a law on every edge-sample pair: the staged row on Concrete and the evaluator each answer the
/// oracle.
#[cfg(test)]
fn check_kinds<K: LawKind, O: LawOracle>(law: &[(K, O)]) {
    for &(kind, oracle) in law {
        for &sample_left in &EDGE_NUMBERS {
            for &sample_right in &EDGE_NUMBERS {
                let (left, right) = kind.operands(sample_left, sample_right);
                let expected = oracle.evaluate(left, right);
                let staged = kind.staged(left, right);
                assert!(
                    staged.is_some_and(|actual| same_number(expected, actual)),
                    "{kind:?} staged on {left} {right}: oracle {expected}, Concrete {staged:?}"
                );
                if let Some(applied) = kind.applied(left, right) {
                    assert!(
                        same_number(expected, applied),
                        "{kind:?} applied on {left} {right}: oracle {expected}, apply {applied}"
                    );
                }
            }
        }
    }
}

/// A table that gives the family's effects to its opcode, and no effects to any other row.
#[cfg(test)]
struct FamilyTable {
    op: u16,
    effects: Effects,
}

#[cfg(test)]
impl RowTable for FamilyTable {
    fn cost(&self, _row: RowRef) -> Cost {
        Cost::ir(1)
    }
    fn effects(&self, row: RowRef) -> Effects {
        if row.op == self.op { self.effects } else { Effects::PURE }
    }
    fn guard_cost(&self, _fact: u32) -> Cost {
        Cost::ir(GUARD_IR_COST.into())
    }
}

/// The price of a guard's test in the family table.
#[cfg(test)]
const GUARD_IR_COST: u8 = 2;

/// The fact a guard tests in the family laws.
#[cfg(test)]
const GUARD_FACT: u32 = 9;

/// `seq(guard, row)` over a family's row has the effects of the guard and of the row together.
#[cfg(test)]
fn check_guarded<K: 'static, O: 'static>(family: &RowFamily<K, O>) {
    let table = FamilyTable { op: family.op as u16, effects: family.effects };
    let row = Combinator::leaf(RowRef::new(family.op as u16, 0));
    let guard = Combinator::guard(GUARD_FACT, row.clone());
    let composite = Combinator::seq(guard.clone(), row.clone());
    let expected = guard.effects(&table).union(row.effects(&table));
    assert_eq!(composite.effects(&table), expected);
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_rows::cost::CALIBRATED;

    /// Each operation of a family has exactly one entry in its law.
    fn covers<K: PartialEq + std::fmt::Debug, O>(law: &[(K, O)], all: &[K]) {
        assert_eq!(law.len(), all.len());
        for operation in all {
            assert_eq!(law.iter().filter(|(key, _)| key == operation).count(), 1);
        }
    }

    #[test]
    fn the_family_runs_the_binary_opcode_with_its_effects() {
        assert_eq!(BINARY_ARITHMETIC.op, Op::Binary);
        assert_eq!(BINARY_ARITHMETIC.effects, Op::Binary.effect());
    }

    #[test]
    fn every_law_covers_its_family_once() {
        covers(BINARY_ARITHMETIC.law, NumberArithmetic::ALL);
        covers(BINARY_RELATION.law, NumberRelation::ALL);
        covers(BINARY_BITWISE.law, NumberBitwise::ALL);
        covers(UNARY.law, NumberUnary::ALL);
    }

    #[test]
    fn every_family_is_priced_by_its_cost_kind() {
        for cost in [BINARY_ARITHMETIC.cost, BINARY_RELATION.cost, BINARY_BITWISE.cost, UNARY.cost, INC_DEC.cost] {
            assert!(CALIBRATED.get(cost) > 0);
        }
    }
}
