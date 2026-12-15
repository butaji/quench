//! The staged Number return on the concrete stage.

use super::test_frame::{Hooks, Ret, TestFrame};
use super::*;
use crate::Value;

/// A frame over `registers` whose return leaves with a Number and declines any other word.
fn frame(registers: Vec<u64>) -> TestFrame<'static> {
    TestFrame::with(
        registers,
        Hooks {
            ret: Ret::Number(Edge::Following),
            ..Default::default()
        },
    )
}

#[test]
fn a_staged_return_leaves_with_a_number_and_leaves_unresolved_for_any_other_value() {
    let mut stage = crate::staged::tests::stage();
    let mut numeric = frame(vec![Value::number(2.5).to_bits()]);
    assert!(matches!(
        step(&mut stage, &mut numeric, Operation::Return { source: 0 }),
        Step::Control(_)
    ));
    assert_eq!(numeric.returned, Some(Value::number(2.5).to_bits()));
    let mut other = frame(vec![Value::UNDEFINED.to_bits()]);
    assert!(matches!(
        step(&mut stage, &mut other, Operation::Return { source: 0 }),
        Step::Unresolved
    ));
    assert_eq!(other.returned, None);
}
