//! The comparison jumps on the interpreter's stage (`Concrete`).
use super::*;
use crate::ValueType;
use crate::bytecode::{Op, Register};
use crate::staged::test_frame::{Hooks, TestFrame, concrete};
use crate::staged::{
    Arenas, ArithFrame, Concrete, Constant, Edge, EnvironmentFrame, Frame, GlobalFrame, NoPlans,
    NumericFrame, OperandObservation, PropertyFrame, Stage,
};
use crate::typed_ir::Type;
use oxc_ast::ast::BinaryOperator;
mod nullish_and_equality;
mod relation_jumps;

/// A register file over `values` that answers the general decisions it is asked, as its hooks say;
/// `to_int32` reads the Number operands by ToInt32.
fn probe(values: &[Value]) -> TestFrame<'static> {
    TestFrame::with(
        values.iter().map(|value| value.to_bits()).collect(),
        Hooks {
            decides: true,
            to_int32: true,
            tagged_number_fact: Some(()),
            ..Default::default()
        },
    )
}

/// The step of the comparison jump of registers 0 and 1 over `frame`.
fn run(frame: &mut TestFrame<'_>, comparison: Comparison, negate: bool) -> Step<u64, Edge> {
    let operation = Operation::CompareJump {
        comparison,
        left: Operand::register(0),
        right: Operand::register(1),
        negate,
    };
    crate::staged::step(&mut crate::staged::tests::stage(), frame, operation)
}

/// The edge a comparison jump of registers 0 and 1 takes on the interpreter's stage.
fn edge(comparison: Comparison, [left, right]: [Value; 2], negate: bool) -> Edge {
    let mut stage = crate::staged::tests::stage();
    let mut frame = concrete(vec![left.to_bits(), right.to_bits()], None);
    let operation = Operation::CompareJump {
        comparison,
        left: Operand::register(0),
        right: Operand::register(1),
        negate,
    };
    match crate::staged::step(&mut stage, &mut frame, operation) {
        Step::Control(edge) => edge,
        _ => panic!("a relation of Numbers jumps one way or the other"),
    }
}

/// The relation by the language's own operators over binary64, independent of the staged one.
fn relation_holds(relation: NumberRelation, left: f64, right: f64) -> bool {
    match relation {
        NumberRelation::Equal => left == right,
        NumberRelation::NotEqual => left != right,
        NumberRelation::LessThan => left < right,
        NumberRelation::LessEqual => left <= right,
        NumberRelation::GreaterThan => left > right,
        NumberRelation::GreaterEqual => left >= right,
    }
}

const RELATIONS: [NumberRelation; 6] = [
    NumberRelation::Equal,
    NumberRelation::NotEqual,
    NumberRelation::LessThan,
    NumberRelation::LessEqual,
    NumberRelation::GreaterThan,
    NumberRelation::GreaterEqual,
];

/// `JumpBinaryFalse` decodes to a jump on the failing comparison: an equality to its strictness
/// and negation, a relational operator to its relation, any other operator to itself.
/// The operation `operator`'s `JumpBinaryFalse` (over registers 1 and 2, jumping to 9) decodes to.
fn decode_comparison_jump(operator: BinaryOperator) -> Option<Operation<u64, ()>> {
    let (left, right) = (Operand::register(1).0, Operand::register(2).0);
    let instruction = WideInstruction::new(Op::JumpBinaryFalse, operator as u16, left, right, 9);
    Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::EMPTY)
}

#[test]
fn jump_binary_false_decodes_to_a_jump_where_the_comparison_fails() {
    let Some(jump) =
        decode_comparison_jump(BinaryOperator::LessThan).and_then(Operation::as_compare_jump)
    else {
        panic!("a comparison jump decodes")
    };
    let (comparison, left, right, negate) = (jump.comparison, jump.left, jump.right, jump.negate);
    assert_eq!(
        comparison,
        Comparison::Relation {
            relation: NumberRelation::LessThan,
            domain: Domain::Float64
        }
    );
    assert_eq!(
        (left.register_index(), right.register_index(), negate),
        (Some(1), Some(2), true)
    );
    equality_operators_decode_to_equality_comparisons();
    instanceof_and_in_decode_to_the_vm_comparisons();
}

fn equality_operators_decode_to_equality_comparisons() {
    for (operator, strict, negated) in [
        (BinaryOperator::Equality, false, false),
        (BinaryOperator::Inequality, false, true),
        (BinaryOperator::StrictEquality, true, false),
        (BinaryOperator::StrictInequality, true, true),
    ] {
        let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) = decode_comparison_jump(operator).and_then(Operation::as_compare_jump)
        else {
            panic!("a comparison jump decodes")
        };
        assert_eq!(comparison, Comparison::Equality { strict, negated });
        assert_eq!(
            comparison.operator(),
            Some(operator as u32),
            "the VM decides it by its own operator"
        );
    }
}

fn instanceof_and_in_decode_to_the_vm_comparisons() {
    let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) =
        decode_comparison_jump(BinaryOperator::Instanceof).and_then(Operation::as_compare_jump)
    else {
        panic!("a comparison jump decodes")
    };
    assert_eq!(
        (comparison, comparison.operator()),
        (
            Comparison::Instanceof,
            Some(BinaryOperator::Instanceof as u32)
        )
    );
    let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) =
        decode_comparison_jump(BinaryOperator::In).and_then(Operation::as_compare_jump)
    else {
        panic!("a comparison jump decodes")
    };
    assert_eq!(comparison, Comparison::Operator(BinaryOperator::In as u32));
}

/// Whether the language's equality holds of `left` and `right`, for a pair their words decide;
/// `None` for any other pair.
fn equality_the_words_decide(left: Value, right: Value, strict: bool) -> Option<bool> {
    let nullish_pair = !strict
        && [left, right]
            .iter()
            .all(|value| value.is_null() || value.is_undefined());
    let same = left == right && left.as_number().is_none_or(|number| !number.is_nan());
    let decided =
        left == right || (left.as_int().is_some() && right.as_int().is_some()) || nullish_pair;
    decided.then_some(same || nullish_pair)
}

/// The nullish test of register 0 against `expected` (`Operand` 1 is its constant side).
fn nullish_test(expected: ValueType, strict: bool, negated: bool) -> Comparison {
    Comparison::Nullish {
        expected,
        strict,
        negated,
    }
}

/// The int32 bits the language's own operators make of two int32 values, independent of the staged ones.
fn bits(operation: NumberBitwise, left: i32, right: i32) -> i32 {
    let count = right as u32 & 31;
    match operation {
        NumberBitwise::And => left & right,
        NumberBitwise::Or => left | right,
        NumberBitwise::Xor => left ^ right,
        NumberBitwise::ShiftLeft => left.wrapping_shl(count),
        NumberBitwise::ShiftRight => left >> count,
        NumberBitwise::ShiftRightUnsigned => ((left as u32) >> count) as i32,
    }
}

mod walk;

/// The VM's decision of `operator` over the registers 0 and 1, as a jump asks for it.
fn registers_decision(operator: u32) -> GeneralBinary {
    GeneralBinary {
        operator,
        left: Operand::register(0),
        right: Operand::register(1),
    }
}

#[test]
fn comparison_domains_are_symmetric_and_preserve_absence() {
    use super::Held::{Byte, Float64, Int32, MaybeNumber, Optional, Other, Word};
    let all = [Int32, Float64, Optional, MaybeNumber, Word, Byte, Other];
    for left in all {
        for right in all {
            for flag in [false, true] {
                assert_eq!(pair_fact(left, right, flag), pair_fact(right, left, flag));
            }
        }
    }
    for optional in [Optional, MaybeNumber] {
        for numeric in [Int32, Float64] {
            assert_eq!(pair_fact(optional, numeric, false), Some(PairFact::Number(Domain::Float64)));
            assert_eq!(pair_fact(optional, numeric, true), Some(PairFact::Absent));
        }
        for other in [Optional, MaybeNumber] {
            assert_eq!(pair_fact(optional, other, false), Some(PairFact::Absent));
        }
        for unrelated in [Byte, Word, Other] {
            assert_eq!(pair_fact(optional, unrelated, true), None);
        }
    }
}
