//! Wasm runtime tests: root selection.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;

/// Lowers `name` as a module whose entry 0 is the first body. Every body takes no
/// parameters and no locals and returns one i32.
fn lower_i32_result_bodies<const N: usize>(
    name: &str,
    bodies: [Vec<Operator<'static>>; N],
) -> quench_runtime::WasmI32Function {
    quench_runtime::Engine::lower_wasm_i32_module(
        name,
        0,
        bodies
            .into_iter()
            .map(|operators| (0, 0, true, operators.into_iter().map(Ok))),
    )
    .unwrap()
}

#[test]
fn compiled_wasm_root_selection_leaves_unselected_functions_interpreted() {
    let module = lower_i32_result_bodies(
        "compiled-wasm-root-closure",
        [
            vec![
                Operator::Call { function_index: 1 },
                Operator::I32Const { value: 0 },
                Operator::I32Add,
                Operator::End,
            ],
            vec![Operator::I32Const { value: 42 }, Operator::End],
            vec![Operator::I32Const { value: 7 }, Operator::End],
        ],
    );
    let function = module.select_function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(42));
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert!(vm.install_compiled_root_for_test(program, Value::NULL, 0));

    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(42));
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("root closure installed");
    assert_eq!(compiled.native_entries(0), Some(1));
    assert_eq!(compiled.native_entries(1), None);
    assert_eq!(compiled.native_entries(2), None);
}

#[test]
fn compiled_wasm_root_only_calls_unselected_known_callees_in_the_vm() {
    let module = lower_i32_result_bodies(
        "compiled-wasm-root-only-callout",
        [
            vec![
                Operator::Call { function_index: 1 },
                Operator::I32Const { value: 2 },
                Operator::I32Add,
                Operator::End,
            ],
            vec![Operator::I32Const { value: 40 }, Operator::End],
            vec![Operator::I32Const { value: 7 }, Operator::End],
        ],
    );
    let function = module.select_function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(42));
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert!(vm.install_compiled_root_only_for_test(program, Value::NULL, 0));

    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(42));
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("root-only artifact installed");
    assert!(compiled.has_function(0));
    assert!(!compiled.has_function(1));
    assert!(!compiled.has_function(2));
    assert_eq!(compiled.native_entries(0), Some(1));
}

#[test]
fn compiled_wasm_root_only_rejects_an_invalid_selected_function() {
    let function = quench_runtime::Engine::lower_wasm_i32_function(
        "compiled-wasm-root-only-admission",
        0,
        0,
        true,
        [Operator::I32Const { value: 9 }, Operator::End]
            .into_iter()
            .map(Ok),
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(9));
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    assert!(!vm.install_compiled_root_only_for_test(program, Value::NULL, 1));
    assert!(vm.program_state.programs.compiled(program).is_none());
}

#[test]
fn compiled_wasm_root_first_promotes_a_hot_fallback_callee() {
    let module = root_first_hot_fallback_fixture();
    assert_root_calls_fallback_callee(&module);
    let expected = 1_680;
    let (root_first_vm, program) = run_root_first_hot_fallback(&module, expected);
    assert_root_first_initial_artifact(&root_first_vm, program);
    assert!(matches!(
        root_first_vm
            .program_state
            .programs
            .wasm_tier_state(program, 1),
        Some(
            quench_runtime::vm::program_store::WasmTierState::Attempted
                | quench_runtime::vm::program_store::WasmTierState::Compiled(_)
        )
    ));
    let tier = root_first_vm
        .programs
        .wasm_tier(program, 1)
        .expect("hot fallback callee is promoted");
    assert_eq!(tier.native_entries(1), Some(9));
    assert_strict_root_only_leaves_callee_interpreted(&module, expected);
}

/// Asserts that the root (function 0) of `module` calls function 1 as a known callee.
fn assert_root_calls_fallback_callee(module: &quench_runtime::WasmI32Function) {
    let program_code = &module.module.program;
    let root_code = &program_code.function(0);
    let root_instructions = root_code
        .code
        .iter()
        .map(|packed| root_code.widened(*packed))
        .collect::<Vec<_>>();
    assert!(
        root_instructions.iter().any(|instruction| {
            instruction.op().is_call_known() && instruction.known_function_index() == 1
        }),
        "root instructions: {root_instructions:?}"
    );
}

/// Runs the hot fallback fixture in a root-first compiled VM, asserts its result, and
/// returns the VM with the fixture's program.
fn run_root_first_hot_fallback(
    module: &quench_runtime::WasmI32Function,
    expected: i32,
) -> (Vm, quench_runtime::vm::program_store::ProgramId) {
    let function = module.select_function(0).unwrap();
    let program_code = &module.module.program;
    let mut root_first_vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(
        root_first_vm.execute_wasm_i32(&function, &[]).unwrap(),
        Some(expected)
    );
    let program = root_first_vm
        .programs
        .find_shared(program_code)
        .expect("registered Wasm program");
    root_first_vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);

    let result = crate::compiled::with_wasm_jit_mode_for_test(false, true, Some(0), || {
        root_first_vm.execute_wasm_i32(&function, &[])
    })
    .unwrap();
    assert_eq!(result, Some(expected));
    (root_first_vm, program)
}

/// Asserts that root-only admission of the hot fallback fixture keeps its callee
/// interpreted while still returning `expected`.
fn assert_strict_root_only_leaves_callee_interpreted(
    module: &quench_runtime::WasmI32Function,
    expected: i32,
) {
    let function = module.select_function(0).unwrap();
    let program_code = &module.module.program;
    let mut strict_root_only_vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(
        strict_root_only_vm
            .execute_wasm_i32(&function, &[])
            .unwrap(),
        Some(expected)
    );
    let strict_program = strict_root_only_vm
        .programs
        .find_shared(program_code)
        .expect("registered strict-root-only Wasm program");
    strict_root_only_vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let result = crate::compiled::with_wasm_jit_mode_for_test(true, false, Some(0), || {
        strict_root_only_vm.execute_wasm_i32(&function, &[])
    })
    .unwrap();
    assert_eq!(result, Some(expected));
    assert!(
        strict_root_only_vm
            .programs
            .wasm_tier(strict_program, 1)
            .is_none()
    );
}

fn assert_root_first_initial_artifact(
    root_first_vm: &Vm,
    program: quench_runtime::vm::program_store::ProgramId,
) {
    let root_artifact = root_first_vm
        .programs
        .compiled(program)
        .flatten()
        .expect("root-first initial artifact");
    assert!(root_artifact.has_function(0));
    assert!(!root_artifact.has_function(1));
    assert!(!root_artifact.has_function(2));
    assert_eq!(root_artifact.native_entries(0), Some(1));
}

#[test]
fn compiled_wasm_root_first_does_not_promote_when_root_admission_fails() {
    let module = root_first_hot_fallback_fixture();
    let function = module.select_function(0).unwrap();
    let program_code = &module.module.program;
    let expected = 1_680;
    let mut vm = Vm::new(quench_runtime::SystemHost);
    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(expected));
    let program = vm
        .programs
        .find_shared(program_code)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);

    let result =
        crate::compiled::with_wasm_jit_mode_for_test(false, true, Some(usize::MAX), || {
            vm.execute_wasm_i32(&function, &[])
        })
        .unwrap();
    assert_eq!(result, Some(expected));
    assert!(matches!(
        vm.program_state.programs.compiled(program),
        Some(None)
    ));
    assert!(vm.program_state.programs.wasm_tier(program, 1).is_none());
    assert!(vm.program_state.programs.wasm_tier(program, 2).is_none());
}
