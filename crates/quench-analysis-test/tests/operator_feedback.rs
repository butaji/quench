//! Feedback can settle without changing the proof carried by an operator.
use quench_runtime::bytecode::Op;
use quench_runtime::vm::engine_types::{OPERANDS_NOTED, RowKind, operand_class};
use quench_runtime::vm::operations::binary_operator::Addition;

#[test]
fn feedback_twins_have_distinct_images_and_one_guard() {
    let mut images = std::collections::HashSet::new();
    for base in 0..OPERANDS_NOTED {
        let noted = base | OPERANDS_NOTED;
        assert_eq!(operand_class(base), operand_class(noted));
        let row = |form: u8| {
            RowKind::of(
                "operator_row",
                &[Op::Binary as u64, 0, u64::from(Addition), u64::from(form)],
            )
        };
        let (plain, settled) = (row(base), row(noted));
        assert!(images.insert(plain) && images.insert(settled));
        assert!(plain.quickened().is_some());
        assert_eq!(plain.quickened(), settled.quickened());
    }
}

#[test]
fn const_comparisons_preserve_the_operator_family() {
    use quench_runtime::staged::Comparison;
    use quench_runtime::vm::operations::{
        BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, NumberRelation, binary_operator as op,
    };
    const OPERATORS: [u32; 10] = [
        op::Equality, op::Inequality, op::StrictEquality, op::StrictInequality,
        BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL,
        op::LessThan, op::LessEqualThan, op::GreaterThan, op::GreaterEqualThan,
    ];
    const COMPARISONS: [Comparison; OPERATORS.len()] = {
        let mut rows = [Comparison::Operator(0); OPERATORS.len()];
        let mut i = 0;
        while i < OPERATORS.len() {
            rows[i] = Comparison::of_operator(OPERATORS[i]);
            i += 1;
        }
        rows
    };
    for (code, row) in OPERATORS.into_iter().zip(COMPARISONS) {
        match row {
            Comparison::Relation { relation, .. } => {
                assert_eq!(Some(relation), NumberRelation::from_operator(code));
            }
            Comparison::Equality { .. } | Comparison::ValueEquality { .. } => {
                assert_eq!(row.operator(), Some(code));
            }
            _ => panic!("unclassified comparison {code}"),
        }
    }
}
