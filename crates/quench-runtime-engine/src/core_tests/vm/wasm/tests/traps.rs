//! Wasm runtime tests: traps.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;

#[test]
fn unreachable_trap_unwinds_the_shared_activation() {
    let function = quench_runtime::Engine::lower_wasm_i32_function(
        "unreachable-unwind",
        0,
        0,
        true,
        [Operator::Unreachable, Operator::End].into_iter().map(Ok),
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(
        vm.execute_wasm_i32(&function, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    assert!(vm.call_stack.frames.is_empty());
    vm.collect_now(function.residual());
}

#[test]
fn compiled_wasm_unreachable_raises_the_interpreter_trap() {
    // Rejected from the eager artifact, the function reaches the tier.
    crate::compiled::with_eager_unreachable_rejected_for_test(|| {
        let module = lower_unreachable_trap_module();
        let function = module.select_function(0).unwrap();
        let (mut vm, program) = trap_in_interpreter_then_compiled(&function);
        let compiled = vm
            .programs
            .compiled(program)
            .flatten()
            .expect("default Wasm compilation installed");
        assert_eq!(compiled.native_entries(0), None);
        assert_trapping_entries_count_toward_promotion(&mut vm, &function, program);
        assert_eq!(
            vm.execute_wasm_i32(&function, &[]).unwrap_err().wasm_trap(),
            Some(quench_runtime::WasmTrap::Unreachable)
        );
        assert_hot_root_is_tiered(&vm, program);
        assert_root_only_compiled_trap_entry(&function);
    });
}

#[test]
fn compiled_wasm_unreachable_lowers_to_a_native_trap() {
    let module = lower_unreachable_trap_module();
    let function = module.select_function(0).unwrap();
    let (mut vm, program) = trap_in_interpreter_then_compiled(&function);
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("default Wasm compilation installed");
    // A small function's `unreachable` lowers to a native trap: the eager artifact holds
    // it, so no tier promotion follows.
    assert_eq!(compiled.native_entries(0), Some(1));
    for _ in 0..usize::from(
        quench_runtime::vm::tier_policy::TierRows::PROCESS
            .table()
            .wasm
            .promotion_entries,
    ) {
        assert_eq!(
            vm.execute_wasm_i32(&function, &[]).unwrap_err().wasm_trap(),
            Some(quench_runtime::WasmTrap::Unreachable)
        );
    }
    assert_eq!(
        compiled.native_entries(0),
        Some(
            1 + u64::from(
                quench_runtime::vm::tier_policy::TierRows::PROCESS
                    .table()
                    .wasm
                    .promotion_entries
            )
        )
    );
    assert!(vm.program_state.programs.wasm_tier(program, 0).is_none());
    assert_root_only_compiled_trap_entry(&function);
}

/// Traps `function` in the interpreter, then once more after switching to compiled mode.
/// Returns the VM and the function's program.
fn trap_in_interpreter_then_compiled(
    function: &quench_runtime::WasmI32Function,
) -> (Vm, quench_runtime::vm::program_store::ProgramId) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    assert_eq!(
        vm.execute_wasm_i32(function, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert_eq!(
        vm.execute_wasm_i32(function, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    (vm, program)
}

/// Asserts that the counter of the trapping entry of `function` stops one entry short of
/// the promotion threshold, with no tier installed yet.
fn assert_trapping_entries_count_toward_promotion(
    vm: &mut Vm,
    function: &quench_runtime::WasmI32Function,
    program: quench_runtime::vm::program_store::ProgramId,
) {
    assert!(
        matches!(vm.program_state.programs.wasm_tier_state(program, 0), Some(quench_runtime::vm::program_store::WasmTierState::Counting(n)) if n == 1)
    );

    for _ in 0..(quench_runtime::vm::tier_policy::TierRows::PROCESS
        .table()
        .wasm
        .promotion_entries as usize
        - 2)
    {
        assert_eq!(
            vm.execute_wasm_i32(function, &[]).unwrap_err().wasm_trap(),
            Some(quench_runtime::WasmTrap::Unreachable)
        );
    }
    assert!(
        matches!(vm.program_state.programs.wasm_tier_state(program, 0), Some(quench_runtime::vm::program_store::WasmTierState::Counting(n)) if n == quench_runtime::vm::tier_policy::TierRows::PROCESS.table().wasm.promotion_entries - 1)
    );
    assert!(vm.program_state.programs.wasm_tier(program, 0).is_none());
}

/// Asserts that the hot trapping root of `program` has been tiered into a native entry.
fn assert_hot_root_is_tiered(vm: &Vm, program: quench_runtime::vm::program_store::ProgramId) {
    let tier = vm
        .programs
        .wasm_tier(program, 0)
        .expect("hot Wasm root is tiered after the entry threshold");
    assert_eq!(tier.native_entries(0), Some(1));
    assert!(matches!(
        vm.program_state.programs.wasm_tier_state(program, 0),
        Some(
            quench_runtime::vm::program_store::WasmTierState::Attempted
                | quench_runtime::vm::program_store::WasmTierState::Compiled(_)
        )
    ));
}

/// Asserts that a root-only install of `function` compiles its root into a native entry
/// that also traps `unreachable`.
fn assert_root_only_compiled_trap_entry(function: &quench_runtime::WasmI32Function) {
    let mut root_vm = Vm::new(quench_runtime::SystemHost);

    root_vm
        .program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    assert_eq!(
        root_vm
            .execute_wasm_i32(function, &[])
            .unwrap_err()
            .wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    let root_program = root_vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered root Wasm program");
    root_vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert!(root_vm.install_compiled_root_for_test(root_program, Value::NULL, 0));
    assert_eq!(
        root_vm
            .execute_wasm_i32(function, &[])
            .unwrap_err()
            .wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    let root_compiled = root_vm
        .programs
        .compiled(root_program)
        .flatten()
        .expect("experimental root compilation installed");
    assert_eq!(root_compiled.native_entries(0), Some(1));
}

fn lower_unreachable_trap_module() -> quench_runtime::WasmI32Function {
    let module = quench_runtime::Engine::lower_wasm_i32_module(
        "compiled-wasm-unreachable-trap",
        0,
        [
            (0, 0, true, vec![Operator::Unreachable, Operator::End]),
            (
                0,
                0,
                true,
                vec![Operator::I32Const { value: 7 }, Operator::End],
            ),
        ]
        .into_iter()
        .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap();
    module
}

#[test]
fn nested_call_trap_unwinds_every_shared_activation() {
    let function = quench_runtime::Engine::lower_wasm_i32_module(
        "nested-unwind",
        1,
        [
            (0, 0, true, vec![Operator::Unreachable, Operator::End]),
            (
                0,
                0,
                true,
                vec![Operator::Call { function_index: 0 }, Operator::End],
            ),
        ]
        .into_iter()
        .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(
        vm.execute_wasm_i32(&function, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    assert!(vm.call_stack.frames.is_empty());
    vm.collect_now(function.residual());
}

#[test]
fn integer_traps_unwind_the_shared_activation() {
    let operators = [
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32DivS,
        Operator::End,
    ];
    let function = quench_runtime::Engine::lower_wasm_i32_function(
        "trap-unwind",
        2,
        0,
        true,
        operators.into_iter().map(Ok),
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    for args in [[1, 0], [i32::MIN, -1]] {
        assert!(
            vm.execute_wasm_i32(&function, &args)
                .unwrap_err()
                .wasm_trap()
                .is_some()
        );
        assert!(vm.call_stack.frames.is_empty());
        vm.collect_now(function.residual());
    }
    assert_eq!(vm.execute_wasm_i32(&function, &[7, 2]).unwrap(), Some(3));
    assert!(vm.call_stack.frames.is_empty());
}
