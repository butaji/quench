use super::super::{Op, Traits};

/// The ops a predicate selects over the whole catalog.
fn selected(predicate: impl Fn(Op) -> bool) -> Vec<Op> {
    (0..Op::COUNT)
        .filter_map(Op::from_index)
        .filter(|op| predicate(*op))
        .collect()
}

fn assert_selects(predicate: impl Fn(Op) -> bool, expected: &[Op]) {
    let found = selected(predicate);
    assert_eq!(
        found.len(),
        expected.len(),
        "selected {found:?}, expected {expected:?}"
    );
    assert!(
        expected.iter().all(|op| found.contains(op)),
        "selected {found:?}, expected {expected:?}"
    );
}

#[test]
fn op_class_roles_select_the_ops_they_replaced() {
    assert_selects(Op::compares_and_jumps, &[Op::JumpBinaryFalse]);
    assert_selects(Op::copies_register, &[Op::Move]);
    assert_selects(Op::suspends, &[Op::Await, Op::Yield, Op::YieldStar]);
    assert_selects(
        Op::is_binary_arithmetic,
        &[Op::Binary, Op::NumericAdd, Op::NumericMultiply],
    );
    assert_selects(
        Op::is_indexed_access,
        &[Op::GetIndex, Op::SetIndex, Op::RequireObjectCoercible],
    );
    assert_selects(Op::stores_element, &[Op::SetIndex]);
    assert_selects(Op::stores_name, &[Op::StoreName]);
    assert_selects(
        Op::loads_name,
        &[Op::LoadName, Op::LoadNameCall, Op::LoadNameTypeof],
    );
    assert_selects(Op::is_throwing_name_load, &[Op::LoadName, Op::LoadNameCall]);
    assert_selects(Op::reads_arguments, &[Op::ArgumentsLength, Op::ArgumentGet]);
    assert_selects(Op::is_ordinary_call, &[Op::Call, Op::CallArray]);
    assert_selects(Op::captures_environment, &[Op::MakeClosure, Op::CloneEnv]);
    assert_selects(Op::is_truthiness_jump, &[Op::JumpFalse, Op::JumpTrue]);
    assert_selects(Op::addresses_capture, &[Op::LoadCapture, Op::StoreCapture]);
    assert_selects(
        Op::addresses_env_local,
        &[Op::LoadEnvLocal, Op::StoreEnvLocal],
    );
    assert_selects(Op::loads_frame_local, &[Op::LoadLocal, Op::LoadLocalPlain]);
    assert_selects(
        Op::is_relocatable_local_access,
        &[Op::LoadLocal, Op::StoreLocal],
    );
    assert_selects(|op| op.traits().has(Traits::PLAIN_CALL), &[Op::Call]);
}
