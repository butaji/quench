//! The projected row can discard the result count only with a proof.
use quench_runtime::bytecode::{Op, Register, RETURN_NO_VALUES, RETURN_ONE_VALUE, WideInstruction};
use quench_runtime::staged::{DecodeContext, Operation};

#[test]
fn zero_results_and_one_nil_remain_distinct_for_callers() {
    type Row = Operation<(), ()>;
    const SOURCE: Register = Register::from_raw(3);
    let ret = |count| WideInstruction::new(Op::Return, 3, count, 0, 0);
    let context = DecodeContext::EMPTY;
    let project = |count, dead| Row::decode_projected(ret(count), context, (|| (), ()), dead);
    assert!(Row::decode(ret(RETURN_NO_VALUES), context).is_none());
    assert!(project(RETURN_NO_VALUES, false).is_none());
    assert!(matches!(
        project(RETURN_NO_VALUES, true),
        Some(Row::Return { source: SOURCE })
    ));
    assert!(matches!(
        project(RETURN_ONE_VALUE, false),
        Some(Row::Return { source: SOURCE })
    ));
}
