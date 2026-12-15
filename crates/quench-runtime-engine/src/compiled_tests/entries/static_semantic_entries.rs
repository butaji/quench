//! Compiled runtime tests: entries: static semantic entries.
use crate::engine_prelude::engine_types::{JIT_NATIVE_ENTRY_SAMPLE_INTERVAL, JsStepDispatch};
use crate::compiled::CallContext;

use super::*;

#[test]
fn static_semantic_entry_rejects_mismatched_or_invalid_opcodes_before_effects() {
    let mut vm = semantic_vm("globalThis.x = 1;");
    let (pc, _) = semantic_instruction(&vm, Op::SetField);
    let before = vm.frames[0].registers.clone();
    for entry in [
        native_js_operation_entry::<{ Op::LoadConst as usize }>,
        native_js_operation_entry::<{ Op::COUNT }>,
        native_js_operation_entry::<{ usize::MAX }>,
    ] {
        let (status, _, outcome) = invoke_semantic(&mut vm, pc, entry);
        assert_eq!(
            status,
            i64::from(LANE_BODY_THREW),
            "a semantic stop is the body's own exception"
        );
        assert!(outcome.is_none());
        assert!(vm.lane.completion.take_raised().is_some());
        assert_eq!(vm.frames[0].registers[..], before[..]);
    }
}

#[test]
fn static_semantic_entry_admits_wide_opcodes_without_decoding_source_operands() {
    let mut program =
        quench_runtime::Engine::specialize("throw 7;", "wide-semantic-entry.js").unwrap();
    let body = &mut program.functions[0];
    let pc = body
        .instructions()
        .position(quench_runtime::staged::Operation::<u64, ()>::is_throw)
        .unwrap();
    let instruction = body.widened(body.code[pc]);
    let wide_index = body.wide.len();
    body.wide.push(instruction);
    body.code[pc] = quench_runtime::bytecode::Instr::wide(wide_index).unwrap();
    let mut vm = semantic_program(program);
    vm.frames[0].registers[usize::from(instruction.register_a())] = Value::number(7.0);
    let (status, _, _) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::SetField as usize }>,
    );
    assert_eq!(status, i64::from(LANE_BODY_THREW));
    assert!(vm.lane.completion.take_raised().is_some());
    assert_eq!(
        vm.frames[0].registers[usize::from(instruction.register_a())],
        Value::number(7.0)
    );
    let (status, _, _) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::Throw as usize }>,
    );
    assert_eq!(status, i64::from(LANE_BODY_THREW));
    assert_eq!(raise_site_parts(vm.lane.raise_site).1 as usize, pc);
    let error = vm
        .lane
        .completion
        .take_raised()
        .expect("wide Throw must stop with its original value");
    assert_eq!(error.thrown_value(), Some(Value::number(7.0)));
}

#[test]
fn static_semantic_entry_preserves_thrown_value_and_exact_pc() {
    let mut vm = semantic_vm("throw 7;");
    let (pc, instruction) = semantic_instruction(&vm, Op::Throw);
    let value = Value::number(7.0);
    vm.frames[0].registers[usize::from(instruction.register_a())] = value;
    let (status, _, outcome) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::Throw as usize }>,
    );
    assert_eq!(status, i64::from(LANE_BODY_THREW));
    assert!(outcome.is_none());
    assert_eq!(raise_site_parts(vm.lane.raise_site).1 as usize, pc);
    let error = vm
        .lane
        .completion
        .take_raised()
        .expect("semantic throw must be abrupt");
    assert_eq!(error.thrown_value(), Some(value));
}

#[test]
fn static_semantic_entry_checks_termination_before_guest_effects() {
    let mut vm = semantic_vm("globalThis.x = 1;");
    let (pc, instruction) = semantic_instruction(&vm, Op::SetField);
    vm.frames[0].registers[usize::from(instruction.register_b())] = vm.realm.globals;
    vm.frames[0].registers[usize::from(instruction.register_a())] = Value::number(1.0);
    vm.execution.interrupt.request_termination();
    let (status, _, outcome) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::SetField as usize }>,
    );
    assert_eq!(
        status,
        i64::from(quench_facts::call_record::TERMINATED_STATUS),
        "terminated entry must stop"
    );
    assert!(outcome.is_none());
    assert_eq!(
        vm.own_property(vm.realm.globals, instruction.atom_index()),
        None
    );
}
