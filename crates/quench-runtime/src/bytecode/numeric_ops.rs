//! The numeric operator <-> opcode relation, derived from the opcode catalog. A catalog row whose
//! meaning names a binary operator role (`AdditionOperator`, `MultiplicationOperator`) is the
//! specialized opcode of that operator; no other table spells the pairing.

use super::{ImmediateRole, Op};
use crate::vm::operations::binary_operator;

/// The operator code (the parser's `BinaryOperator` discriminant, `binary_operator`) that a
/// catalog meaning names, where it names one. The one place an operator role's code is spelled.
pub const fn role_operator(role: ImmediateRole) -> Option<u32> {
    match role {
        ImmediateRole::AdditionOperator => Some(binary_operator::Addition),
        ImmediateRole::MultiplicationOperator => Some(binary_operator::Multiplication),
        _ => None,
    }
}

/// The operator code of the catalog row at `index`, where that row is specialized to one.
const fn operator_at(index: usize) -> Option<u32> {
    match Op::from_index(index) {
        Some(op) => role_operator(op.immediate_role()),
        None => None,
    }
}

/// Whether two catalog rows name one operator code, which a specialized selector cannot answer.
const fn has_operator_collision() -> bool {
    let mut first = 0;
    while first < Op::COUNT {
        let mut second = first + 1;
        while second < Op::COUNT {
            if let (Some(a), Some(b)) = (operator_at(first), operator_at(second))
                && a == b
            {
                return true;
            }
            second += 1;
        }
        first += 1;
    }
    false
}

const _: () = assert!(
    !has_operator_collision(),
    "two opcode rows name one numeric operator"
);

/// The specialized opcode of `operator`: the catalog row whose meaning names it, else `None`.
pub(crate) const fn specialized_numeric_op(operator: u32) -> Option<Op> {
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(code) = operator_at(index)
            && code == operator
        {
            return Op::from_index(index);
        }
        index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_is_derived_from_operator_rows() {
        assert_eq!(specialized_numeric_op(8), Some(Op::NumericAdd));
        assert_eq!(specialized_numeric_op(10), Some(Op::NumericMultiply));
        assert_eq!(specialized_numeric_op(9), None);
    }
}
