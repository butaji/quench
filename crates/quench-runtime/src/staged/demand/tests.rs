use super::*;
use crate::bytecode::Op;
use crate::vm::operations::binary_operator::{Addition, BitwiseOR};

fn solve(code: &[WideInstruction]) -> Wraps {
    wraps(
        code,
        130,
        |pc| super::super::Operation::number_of(code[pc]),
        |_, operand| operand.register_index().is_some_and(|r| r < 2),
    )
}

#[test]
fn a_loop_can_justify_its_own_wrapping_update() {
    let code = [
        WideInstruction::new(Op::Binary, Register::from_raw(129), Register::from_raw(0), Register::from_raw(1), Addition),
        WideInstruction::new(Op::Binary, Register::from_raw(129), Register::from_raw(129), Register::from_raw(1), Addition),
        WideInstruction::new(Op::JumpFalse, Register::from_raw(0), Register::from_raw(0), Register::from_raw(0), 1),
        WideInstruction::new(Op::Binary, Register::from_raw(2), Register::from_raw(129), Register::from_raw(1), BitwiseOR),
        WideInstruction::new(Op::Return, Register::from_raw(2), Register::from_raw(0), Register::from_raw(0), 0),
    ];
    let result = solve(&code);
    assert_eq!(result.wrapping.iter().collect::<Vec<_>>(), [0, 1]);
    assert!(result.reads_low(1, 129));
    assert!(result.reads_low(3, 129));
    assert!(!result.reads_low(3, 130));
    assert!(!result.reads_low(code.len(), 129));
    let mut observed = code;
    observed[4] = WideInstruction::new(Op::Return, Register::from_raw(129), Register::from_raw(0), Register::from_raw(0), 0);
    assert!(solve(&observed).wrapping.iter().next().is_none());
}

#[test]
fn one_wide_definition_at_a_join_revokes_both_sides_of_the_chain() {
    let mut code = [
        WideInstruction::new(Op::Binary, Register::from_raw(2), Register::from_raw(0), Register::from_raw(1), Addition),
        WideInstruction::new(Op::JumpFalse, Register::from_raw(0), Register::from_raw(0), Register::from_raw(0), 3),
        WideInstruction::new(Op::LoadConst, Register::from_raw(2), Register::from_raw(0), Register::from_raw(0), 0),
        WideInstruction::new(Op::Binary, Register::from_raw(3), Register::from_raw(2), Register::from_raw(1), Addition),
        WideInstruction::new(Op::Binary, Register::from_raw(4), Register::from_raw(3), Register::from_raw(1), BitwiseOR),
        WideInstruction::new(Op::Return, Register::from_raw(4), Register::from_raw(0), Register::from_raw(0), 0),
    ];
    assert!(solve(&code).wrapping.iter().next().is_none());
    // The non-wrapping definition is now unreachable.
    code[1] = WideInstruction::new(Op::Jump, Register::from_raw(0), Register::from_raw(0), Register::from_raw(0), 3);
    let result = solve(&code);
    assert!(result.wrapping.contains(0) && result.wrapping.contains(3));
    assert!(result.reads_low(3, 2));
    assert!(result.reads_low(4, 3));
}
