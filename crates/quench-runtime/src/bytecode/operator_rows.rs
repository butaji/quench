//! The row families of the opcode table. One `row_family!` declaration names the opcode a family's rows run, the
//! effects every row of the family has, the cost kind that prices one of its rows, and the operator codes it covers,
//! each with the oracle its row must agree with (`law`). `opcode_rows.rs` takes a family's effects as its opcodes'
//! effects, and the tier-homomorphism tests take their rows and oracles from `law`, so no row is written twice.

use super::Op;
use super::opcode_rows::READ_THROW;
use crate::vm::operations::{binary_operator, unary_operator};
use quench_rows::Effects;
use quench_rows::cost::CostKind;

/// A family of rows: the opcode they run, the effects they have, the cost kind that prices one of them, and the
/// operator codes they cover, each paired with the oracle of its operation.
pub struct RowFamily<O: 'static> {
    pub op: Op,
    pub effects: Effects,
    pub cost: CostKind,
    pub law: &'static [(u32, O)],
}

/// The `IncDec` operator code of an increment; the `decrement` flag of the row is `DECREMENT`.
const INCREMENT: u32 = 0;
/// The `IncDec` operator code of a decrement.
pub const DECREMENT: u32 = 1;

/// Declares one row family as a constant of the `RowFamily` type: the opcode, the effects, the cost kind, the oracle
/// type, and one `operator code => oracle` pair per operator code the family covers.
macro_rules! row_family {
    ($family:ident: $op:ident, effects $effects:expr, cost $cost:ident, oracle $oracle:ty;
        $($kind:expr => $law:expr),+ $(,)?) => {
        pub const $family: RowFamily<$oracle> = RowFamily {
            op: Op::$op,
            effects: $effects,
            cost: CostKind::$cost,
            law: &[$(($kind, $law)),+],
        };
    };
}

/// The effects of every row that reads a value which may need guest code to coerce, and allocates its result.
const VALUE_EFFECTS: Effects = READ_THROW.union(Effects::ALLOCATES);

row_family! {
    BINARY_ARITHMETIC: Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, oracle fn(f64, f64) -> f64;
    binary_operator::Addition => |left, right| left + right,
    binary_operator::Subtraction => |left, right| left - right,
    binary_operator::Multiplication => |left, right| left * right,
    binary_operator::Division => |left, right| left / right,
}

row_family! {
    BINARY_RELATION: Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, oracle fn(f64, f64) -> bool;
    binary_operator::Equality => |left, right| left == right,
    binary_operator::Inequality => |left, right| left != right,
    binary_operator::LessThan => |left, right| left < right,
    binary_operator::LessEqualThan => |left, right| left <= right,
    binary_operator::GreaterThan => |left, right| left > right,
    binary_operator::GreaterEqualThan => |left, right| left >= right,
}

row_family! {
    BINARY_BITWISE: Binary, effects VALUE_EFFECTS, cost InterpPerBytecode, oracle fn(i32, i32) -> i32;
    binary_operator::BitwiseAnd => |left, right| left & right,
    binary_operator::BitwiseOR => |left, right| left | right,
    binary_operator::BitwiseXOR => |left, right| left ^ right,
    binary_operator::ShiftLeft => |left, right| left.wrapping_shl(right as u32 & 31),
    binary_operator::ShiftRight => |left, right| left >> (right as u32 & 31),
    binary_operator::ShiftRightZeroFill => |left, right| ((left as u32) >> (right as u32 & 31)) as i32,
}

row_family! {
    UNARY: Unary, effects VALUE_EFFECTS, cost InterpPerBytecode, oracle fn(f64) -> f64;
    unary_operator::UnaryPlus => |value| value,
    unary_operator::UnaryNegation => |value| -value,
}

row_family! {
    INC_DEC: IncDec, effects VALUE_EFFECTS, cost InterpPerBytecode, oracle fn(f64) -> f64;
    INCREMENT => |value| value + 1.0,
    DECREMENT => |value| value - 1.0,
}

/// Whether two effect sets are the same set.
const fn same_effects(left: Effects, right: Effects) -> bool {
    left.contains(right) && right.contains(left)
}

/// Whether no operator code is covered twice: a code's oracle is one entry of its family.
const fn kinds_are_distinct<O>(law: &[(u32, O)]) -> bool {
    let mut i = 0;
    while i < law.len() {
        let mut j = i + 1;
        while j < law.len() {
            if law[i].0 == law[j].0 {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}

/// The three binary families run the one `Binary` opcode, which the opcode table takes the arithmetic family's
/// effects for. These checks keep every binary family to that effect and that opcode, and keep each law's codes
/// distinct, at compile time.
const _: () = {
    assert!(BINARY_RELATION.op as u16 == Op::Binary as u16);
    assert!(BINARY_BITWISE.op as u16 == Op::Binary as u16);
    assert!(same_effects(BINARY_ARITHMETIC.effects, BINARY_RELATION.effects));
    assert!(same_effects(BINARY_ARITHMETIC.effects, BINARY_BITWISE.effects));
    assert!(BINARY_RELATION.cost as u8 == BINARY_ARITHMETIC.cost as u8);
    assert!(BINARY_BITWISE.cost as u8 == BINARY_ARITHMETIC.cost as u8);
    assert!(kinds_are_distinct(BINARY_ARITHMETIC.law));
    assert!(kinds_are_distinct(BINARY_RELATION.law));
    assert!(kinds_are_distinct(BINARY_BITWISE.law));
    assert!(kinds_are_distinct(UNARY.law));
    assert!(kinds_are_distinct(INC_DEC.law));
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

    #[test]
    fn the_family_runs_the_binary_opcode_with_its_effects() {
        assert_eq!(BINARY_ARITHMETIC.op, Op::Binary);
        assert_eq!(BINARY_ARITHMETIC.effects, Op::Binary.effect());
    }

    #[test]
    fn every_code_of_the_arithmetic_family_is_an_arithmetic_operator() {
        for (kind, _) in BINARY_ARITHMETIC.law {
            assert!(NumberArithmetic::from_operator(*kind).is_some());
        }
    }

    #[test]
    fn every_code_of_the_relation_and_bitwise_families_is_its_operator() {
        for (kind, _) in BINARY_RELATION.law {
            assert!(NumberRelation::from_operator(*kind).is_some());
        }
        for (kind, _) in BINARY_BITWISE.law {
            assert!(NumberBitwise::from_operator(*kind).is_some());
        }
    }
}
