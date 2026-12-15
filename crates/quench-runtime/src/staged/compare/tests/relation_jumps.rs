//! Staged comparison tests: relation jumps.

use super::*;

#[test]
fn a_completed_relation_observes_only_the_path_that_left_int32() {
    use OperandObservation::{GeneralComparison, Widened};
    let less = Comparison::Relation {
        relation: NumberRelation::LessThan,
        domain: Domain::Float64,
    };
    let equal = Comparison::Equality { strict: true, negated: false };
    for (comparison, left, expected) in [
        (less, Value::integer(1), None),
        (less, Value::number(1.25), Some(Widened)),
        (less, Value::TRUE, Some(GeneralComparison)),
        (equal, Value::TRUE, Some(GeneralComparison)),
    ] {
        let mut frame = probe(&[left, Value::integer(2)]);
        frame.hooks.general = true;
        frame.hooks.answer = Some(true);
        assert!(matches!(run(&mut frame, comparison, false), Step::Control(_)));
        assert_eq!(frame.observations, expected.as_slice());
        assert!(frame.observed_pairs.iter().all(|pair| *pair == [Operand::register(0), Operand::register(1)]));
    }
    let mut miss = probe(&[Value::TRUE, Value::integer(2)]);
    assert!(matches!(run(&mut miss, less, true), Step::Unresolved));
    assert!(miss.observations.is_empty());
}

#[test]
fn a_relation_jump_takes_the_edge_the_language_decides_in_both_domains() {
    let numbers = [0.0, -0.0, 1.0, -3.0, 2.5, f64::NAN, f64::INFINITY];
    for relation in RELATIONS {
        for (left, right) in numbers
            .iter()
            .flat_map(|left| numbers.iter().map(move |right| (*left, *right)))
        {
            let holds = relation_holds(relation, left, right);
            let values = [Value::number(left), Value::number(right)];
            let float = Comparison::Relation {
                relation,
                domain: Domain::Float64,
            };
            assert_eq!(
                edge(float, values, false),
                if holds { Edge::Target } else { Edge::Following },
                "{relation:?} {left} {right}"
            );
            assert_eq!(
                edge(float, values, true),
                if holds { Edge::Following } else { Edge::Target },
                "negated {relation:?} {left} {right}"
            );
        }
    }
}

#[test]
fn an_int32_relation_jump_compares_the_integers() {
    let integers = [-7, 0, 3, i32::MAX, i32::MIN];
    for relation in RELATIONS {
        for (left, right) in integers
            .iter()
            .flat_map(|left| integers.iter().map(move |right| (*left, *right)))
        {
            let holds = relation_holds(relation, f64::from(left), f64::from(right));
            let values = [Value::integer(left), Value::integer(right)];
            let int = Comparison::Relation {
                relation,
                domain: Domain::Int32,
            };
            assert_eq!(
                edge(int, values, true),
                if holds { Edge::Following } else { Edge::Target },
                "{relation:?} {left} {right}"
            );
        }
    }
}

#[test]
fn an_operator_no_relation_names_is_left_to_the_tier() {
    let mut frame = probe(&[Value::UNDEFINED, Value::UNDEFINED]);
    assert!(matches!(
        run(
            &mut frame,
            Comparison::Operator(BinaryOperator::In as u32),
            true
        ),
        Step::Unresolved
    ));
    assert!(frame.binaries.is_empty());
}

/// The bitwise operators decode to their test; the shifts too, and `Comparison::operator` names no
/// VM operator for a test no VM step decides.
#[test]
fn a_bitwise_operator_decodes_to_the_bits_test() {
    for (operator, operation) in [
        (BinaryOperator::BitwiseAnd, NumberBitwise::And),
        (BinaryOperator::BitwiseOR, NumberBitwise::Or),
        (BinaryOperator::BitwiseXOR, NumberBitwise::Xor),
        (BinaryOperator::ShiftLeft, NumberBitwise::ShiftLeft),
        (BinaryOperator::ShiftRight, NumberBitwise::ShiftRight),
        (
            BinaryOperator::ShiftRightZeroFill,
            NumberBitwise::ShiftRightUnsigned,
        ),
    ] {
        let (left, right) = (Operand::register(1).0, Operand::register(2).0);
        let instruction =
            WideInstruction::new(Op::JumpBinaryFalse, operator as u16, left, right, 9);
        let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) =
            Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::EMPTY).and_then(Operation::as_compare_jump)
        else {
            panic!("a comparison jump decodes")
        };
        assert_eq!(comparison, Comparison::Bitwise(operation));
        assert_eq!(comparison.operator(), None);
    }
}

/// Asks `comparison` of registers 0 and 1 for each VM answer: the jump takes the edge the answer names, and the VM
/// is asked for `operator`'s decision of the two registers.
fn assert_jump_is_the_vms_decision_of_registers(comparison: Comparison, operator: u32) {
    for answer in [true, false] {
        let mut frame = probe(&[Value::UNDEFINED, Value::NULL]);
        frame.hooks.answer = Some(answer);
        let step = run(&mut frame, comparison, true);
        assert!(
            matches!(step, Step::Control(edge) if edge == if answer { Edge::Following } else { Edge::Target })
        );
        assert_eq!(
            frame.binaries,
            [registers_decision(operator)]
        );
    }
}

/// `instanceof` is the VM's decision of its two registers by its own operator: the jump takes the
/// edge the answer names, a frame with no VM leaves the row, and an operand that is no register
/// has no decision to ask for.
#[test]
fn an_instanceof_jump_is_the_vms_decision() {
    assert_jump_is_the_vms_decision_of_registers(
        Comparison::Instanceof,
        BinaryOperator::Instanceof as u32,
    );
}

/// A frame with no VM leaves the `instanceof` row, and a constant operand is no register the VM can read.
#[test]
fn an_instanceof_jump_without_a_vm_or_registers_leaves_the_row() {
    let mut frame = probe(&[Value::UNDEFINED, Value::NULL]);
    assert!(
        matches!(
            run(&mut frame, Comparison::Instanceof, true),
            Step::Unresolved
        ),
        "no VM leaves the row"
    );
    let heap = crate::heap::Heap::new();
    let mut stage = Concrete::reading(&heap);
    let operation = Operation::CompareJump {
        comparison: Comparison::Instanceof,
        left: Operand::register(0),
        right: Operand::constant(0).expect("a constant operand"),
        negate: true,
    };
    frame.hooks.answer = Some(true);
    frame.binaries.clear();
    assert!(matches!(
        crate::staged::step(&mut stage, &mut frame, operation),
        Step::Unresolved
    ));
    assert!(
        frame.binaries.is_empty(),
        "a constant operand is no register the VM can read"
    );
}

/// The operator names the comparison a `JumpBinaryFalse` decodes to, which a tier with the
/// operator alone (an interpreter record) asks for directly.
#[test]
fn an_operator_names_the_comparison_a_jump_decodes_to() {
    for operator in [
        BinaryOperator::LessThan,
        BinaryOperator::GreaterEqualThan,
        BinaryOperator::Equality,
        BinaryOperator::StrictInequality,
        BinaryOperator::BitwiseAnd,
        BinaryOperator::ShiftLeft,
        BinaryOperator::Instanceof,
        BinaryOperator::In,
    ] {
        let (left, right) = (Operand::register(1).0, Operand::register(2).0);
        let instruction =
            WideInstruction::new(Op::JumpBinaryFalse, operator as u16, left, right, 9);
        let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) =
            Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::EMPTY).and_then(Operation::as_compare_jump)
        else {
            panic!("a comparison jump decodes")
        };
        assert_eq!(
            comparison,
            Comparison::of_operator(operator as u32),
            "{operator:?}"
        );
    }
}

/// `in` is the VM's decision of its two registers by its own operator, as `instanceof` is: the
/// decode leaves it an operator, and a tier with the VM's residual names it (`Comparison::by_vm`).
#[test]
fn a_membership_jump_is_the_vms_decision() {
    let membership = Comparison::Operator(BinaryOperator::In as u32).by_vm();
    assert_eq!(
        (membership, membership.operator()),
        (Comparison::Membership, Some(BinaryOperator::In as u32))
    );
    for comparison in [
        Comparison::Instanceof,
        Comparison::Operator(BinaryOperator::LessThan as u32),
        Comparison::Equality {
            strict: true,
            negated: false,
        },
    ] {
        assert_eq!(
            comparison.by_vm(),
            comparison,
            "only `in` is the VM's membership"
        );
    }
    assert_jump_is_the_vms_decision_of_registers(Comparison::Membership, BinaryOperator::In as u32);
}

/// A frame with no VM leaves the `in` row, and a constant operand is no register the call-out can carry.
#[test]
fn a_membership_jump_without_a_vm_or_registers_leaves_the_row() {
    let mut frame = probe(&[Value::UNDEFINED, Value::NULL]);
    assert!(
        matches!(
            run(&mut frame, Comparison::Membership, true),
            Step::Unresolved
        ),
        "no VM leaves the row"
    );
    let heap = crate::heap::Heap::new();
    let mut stage = Concrete::reading(&heap);
    frame.hooks.answer = Some(true);
    frame.binaries.clear();
    let operation = Operation::CompareJump {
        comparison: Comparison::Membership,
        left: Operand::constant(0).expect("a constant operand"),
        right: Operand::register(1),
        negate: true,
    };
    assert!(matches!(
        crate::staged::step(&mut stage, &mut frame, operation),
        Step::Unresolved
    ));
    assert!(
        frame.binaries.is_empty(),
        "a constant operand is no register the call-out can carry"
    );
}
