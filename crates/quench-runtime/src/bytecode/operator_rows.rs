//! The operator families of the opcode table: one `operator_family!` declaration names the opcode a family's rows run,
//! the effects every row of the family has, and the operator codes (`kinds`) the family covers. `opcode_rows.rs` takes
//! the family's effects as the opcode's effects, so the effects of an operator row are written once. The test checks
//! the declaration against the opcode table and against the operator codes' own decoder.

use super::Op;
use super::opcode_rows::READ_THROW;
use crate::staged::effects::Effects;
use crate::vm::operations::binary_operator;

/// A family of operator rows: the opcode they run, the effects they have, and the operator codes they cover.
pub(crate) struct OperatorFamily {
    pub(crate) op: Op,
    pub(crate) effects: Effects,
    pub(crate) kinds: &'static [u32],
}

/// Declares one operator family as a constant of the `OperatorFamily` type.
macro_rules! operator_family {
    ($family:ident: $op:ident, effects $effects:expr; $($kind:path),+ $(,)?) => {
        pub(crate) const $family: OperatorFamily = OperatorFamily {
            op: Op::$op,
            effects: $effects,
            kinds: &[$($kind),+],
        };
    };
}

operator_family! {
    BINARY_ARITHMETIC: Binary, effects READ_THROW.union(Effects::MAY_ALLOC);
    binary_operator::Addition,
    binary_operator::Subtraction,
    binary_operator::Multiplication,
    binary_operator::Division,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::operations::NumberArithmetic;

    #[test]
    fn the_family_runs_the_binary_opcode_with_its_effects() {
        assert_eq!(BINARY_ARITHMETIC.op, Op::Binary);
        assert_eq!(BINARY_ARITHMETIC.effects, Op::Binary.effect());
    }

    #[test]
    fn every_kind_of_the_family_is_an_arithmetic_operator() {
        for kind in BINARY_ARITHMETIC.kinds {
            assert!(NumberArithmetic::from_operator(*kind).is_some());
        }
    }
}
