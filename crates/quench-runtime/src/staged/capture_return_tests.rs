//! The staged Number return on the concrete stage.

use crate::staged::tests::ArenaInterpreter as Concrete;
use super::*;
use crate::Value;
use crate::staged::test_frame::{Hooks, NumberProof, Ret, TestFrame};

/// A frame over `registers` whose staged return leaves at the following edge with a Number, and
/// records the word the return left with.
pub fn frame(registers: Vec<u64>) -> TestFrame<'static> {
    TestFrame::with(
        registers,
        Hooks {
            prove: NumberProof::Number,
            ret: Ret::Number(Edge::Following),
            fixed_branch: Some(Edge::Following),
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
