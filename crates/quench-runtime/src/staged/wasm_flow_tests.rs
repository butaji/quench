//! The control-flow table of `staged::wasm_flow`: which opcode is which flow, and where each
//! leaves to, read from the instruction's own targets.

use crate::bytecode::Register;
use super::ConcreteWasm;
use super::machine::MachineStage;
use super::wasm_flow::{Flow, Leave};
use super::wasm_step::Step;
use crate::WasmTrap;
use crate::bytecode::{Op, WideInstruction};

#[test]
fn the_table_names_each_control_opcode() {
    let named = [
        (Op::Jump, Flow::Jump),
        (Op::WasmBranchTable, Flow::Table),
        (Op::WasmSelect, Flow::Select),
        (Op::WasmUnreachable, Flow::Unreachable),
        (Op::Return, Flow::Return),
    ];
    for (op, flow) in named {
        assert_eq!(Flow::of(op), Some(flow), "{op:?}");
        assert_eq!(Step::of(op, 0), Some(Step::Flow(flow)), "{op:?}");
    }
    assert_eq!(Flow::of(Op::WasmI32Add), None);
    assert!(Step::of(Op::Return, 0).is_some_and(Step::returns));
    assert!(!Step::of(Op::Jump, 0).is_some_and(Step::returns));
}

fn jump_to(target: u32) -> WideInstruction {
    WideInstruction::new(Op::Jump, Register::from_raw(0), Register::from_raw(0), Register::from_raw(0), target)
}

#[test]
fn a_jump_leaves_to_its_target_and_a_table_to_its_entries_positions() {
    let jump = jump_to(9);
    assert_eq!(Flow::Jump.leave(3, jump), Leave::Jump(9));
    let table = WideInstruction::new(Op::WasmBranchTable, Register::from_raw(1), Register::from_raw(0), Register::from_raw(0), 2);
    assert_eq!(Flow::Table.leave(4, table), Leave::Table(5..=7));
}

#[test]
fn the_other_flows_leave_where_their_meaning_says() {
    let instruction = jump_to(0);
    assert_eq!(Flow::Select.leave(0, instruction), Leave::Next);
    assert_eq!(Flow::Return.leave(0, instruction), Leave::Return);
    assert_eq!(
        Flow::Unreachable.leave(0, instruction),
        Leave::Trap(WasmTrap::Unreachable)
    );
}

#[test]
fn a_select_takes_the_first_value_where_the_flag_is_set() {
    assert_eq!(ConcreteWasm.select(1, 7, 9), 7);
    assert_eq!(ConcreteWasm.select(0, 7, 9), 9);
    assert_eq!(ConcreteWasm.select(u64::from(u32::MAX), 7, 9), 7);
}
