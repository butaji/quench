//! A known opcode and a dynamically decoded opcode must read identical facts.
use quench_runtime::bytecode::{InstructionField, Op};
use std::hint::black_box;

macro_rules! facts {
    ($op:expr) => {{
        let op = $op;
        (
            op.traits(),
            op.class(),
            op.staged(),
            op.value_step(),
            op.result_layout(),
            op.control_flow_layout(),
            op.immediate_layout(),
            op.immediate_role(),
            op.js_denotation(),
            op.field_layout(InstructionField::A),
            op.field_layout(InstructionField::B),
            op.field_layout(InstructionField::C),
        )
    }};
}

#[test]
fn constant_and_dynamic_columns_agree_for_every_opcode() {
    let expected = const {
        let mut rows = [facts!(Op::from_index(0).unwrap()); Op::COUNT];
        let mut index = 0;
        while let Some(op) = Op::from_index(index) {
            rows[index] = facts!(op);
            index += 1;
        }
        rows
    };
    for (index, row) in expected.into_iter().enumerate() {
        let op = Op::from_index(black_box(index)).unwrap();
        assert!(facts!(op) == row, "projection mismatch for {op:?}");
    }
}
