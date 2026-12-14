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
