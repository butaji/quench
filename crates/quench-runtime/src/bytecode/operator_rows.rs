//! The row families of the opcode table. One `row_family!` declaration names the opcode a family's rows run, the
//! effects every row of the family has, the cost kind that prices one of its rows, and the operations it covers, each
//! with the oracle its row must agree with (`law`). The operations themselves are the enums that
//! `vm/operations/number_rows/operator_families.rs` declares once; `opcode_rows.rs` takes a family's effects as its
//! opcodes' effects, and the tier-homomorphism tests take their rows and oracles from `law`.

use super::Op;
use super::opcode_rows::READ_THROW;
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
/// type, the oracle type, and one `operation => oracle` pair per operation the family covers.
macro_rules! row_family {
    ($family:ident: $op:ident, effects $effects:expr, cost $cost:ident, key $key:ty, oracle $oracle:ty;
        $($operation:expr => $law:expr),+ $(,)?) => {
        pub const $family: RowFamily<$key, $oracle> = RowFamily {
            op: Op::$op,
            effects: $effects,
            cost: CostKind::$cost,
            law: &[$(($operation, $law)),+],
        };
    };
}

/// The effects of every row that reads a value which may need guest code to coerce, and allocates its result.
const VALUE_EFFECTS: Effects = READ_THROW.union(Effects::ALLOCATES);

row_family! {
    BINARY_ARITHMETIC: Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberArithmetic, oracle fn(f64, f64) -> f64;
    NumberArithmetic::Add => |left, right| left + right,
    NumberArithmetic::Subtract => |left, right| left - right,
    NumberArithmetic::Multiply => |left, right| left * right,
    NumberArithmetic::Divide => |left, right| left / right,
}

row_family! {
    BINARY_RELATION: Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberRelation, oracle fn(f64, f64) -> bool;
    NumberRelation::Equal => |left, right| left == right,
    NumberRelation::NotEqual => |left, right| left != right,
    NumberRelation::LessThan => |left, right| left < right,
    NumberRelation::LessEqual => |left, right| left <= right,
    NumberRelation::GreaterThan => |left, right| left > right,
    NumberRelation::GreaterEqual => |left, right| left >= right,
}

row_family! {
    BINARY_BITWISE: Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberBitwise, oracle fn(i32, i32) -> i32;
    NumberBitwise::And => |left, right| left & right,
    NumberBitwise::Or => |left, right| left | right,
    NumberBitwise::Xor => |left, right| left ^ right,
    NumberBitwise::ShiftLeft => |left, right| left.wrapping_shl(right as u32 & 31),
    NumberBitwise::ShiftRight => |left, right| left >> (right as u32 & 31),
    NumberBitwise::ShiftRightUnsigned => |left, right| ((left as u32) >> (right as u32 & 31)) as i32,
}

row_family! {
    UNARY: Unary, effects VALUE_EFFECTS, cost InterpPerBytecode, key NumberUnary, oracle fn(f64) -> f64;
    NumberUnary::Plus => |value| value,
    NumberUnary::Negate => |value| -value,
}

row_family! {
    INC_DEC: IncDec, effects VALUE_EFFECTS, cost InterpPerBytecode, key u32, oracle fn(f64) -> f64;
    INCREMENT => |value| value + 1.0,
    DECREMENT => |value| value - 1.0,
}

/// Whether two effect sets are the same set.
const fn same_effects(left: Effects, right: Effects) -> bool {
    left.contains(right) && right.contains(left)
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
