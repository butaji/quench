use crate::compiled::lane_sites::code_flow::{branch_targets, straight_definition};
use quench_runtime::bytecode::{Op, WideInstruction};
fn row(op: Op, a: u16, b: u16) -> WideInstruction {
    WideInstruction::new(op, a, b, 0, 0)
}

#[test]
fn a_returning_call_has_the_same_source() {
    let code = [
        row(Op::LoadName, 1, 0),
        row(Op::Call, quench_runtime::bytecode::RETURN_REGISTER | 2, 1),
    ];
    assert!(code[1].split_return().1);
    assert_eq!(
        straight_definition(&code, &branch_targets(&[], &code), 1),
        Some(0)
    );
}

#[test]
fn callee_identity_follows_copies_even_if_the_source_is_overwritten() {
    let code = [
        row(Op::LoadName, 1, 0),
        row(Op::Move, 2, 1),
        row(Op::LoadName, 1, 0),
        row(Op::Move, 3, 2),
        row(Op::Call, 4, 3),
    ];
    let entered = branch_targets(&[], &code);
    assert_eq!(straight_definition(&code, &entered, 4), Some(0));
}

#[test]
fn a_method_receiver_is_not_the_method_definition() {
    let code = [row(Op::LoadName, 1, 0), row(Op::CallMethod, 2, 1)];
    assert_eq!(
        straight_definition(&code, &branch_targets(&[], &code), 1),
        None
    );
}

#[test]
fn a_branch_can_replace_the_source_before_a_copy_or_call() {
    let code = [
        row(Op::LoadName, 1, 0),
        row(Op::Move, 2, 1),
        row(Op::Call, 3, 2),
    ];
    for target in [1, 2] {
        let mut entered = branch_targets(&[], &code);
        entered.insert_growing(target);
        assert_eq!(straight_definition(&code, &entered, 2), None);
    }
}

#[test]
fn the_nearest_write_wins_and_an_unbound_copy_has_no_definition() {
    let code = [
        row(Op::LoadName, 1, 0),
        row(Op::Move, 2, 1),
        row(Op::LoadName, 2, 0),
        row(Op::Call, 3, 2),
    ];
    assert_eq!(
        straight_definition(&code, &branch_targets(&[], &code), 3),
        Some(2)
    );
    let unknown = [row(Op::Move, 2, 1), row(Op::Call, 3, 2)];
    assert_eq!(
        straight_definition(&unknown, &branch_targets(&[], &unknown), 1),
        None
    );
}

#[test]
fn a_catch_or_finally_entry_breaks_the_definition_chain() {
    let code = [
        row(Op::LoadName, 1, 0),
        row(Op::Move, 2, 1),
        row(Op::Call, 3, 2),
    ];
    let handler = quench_runtime::bytecode::Handler {
        start: 0,
        end: 1,
        target: 1,
        slot: None,
        return_target: Some(2),
        return_slot: None,
        with_depth: 0,
    };
    let entered = branch_targets(&[handler], &code);
    assert!(entered.contains(1) && entered.contains(2));
    assert_eq!(straight_definition(&code, &entered, 2), None);
}
