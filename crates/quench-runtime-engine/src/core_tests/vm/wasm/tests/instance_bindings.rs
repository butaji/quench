//! Wasm runtime tests: instance bindings.

use super::*;

#[test]
fn wasm_entry_views_preserve_js_roots_and_restore_program_after_traps() {
    let script = quench_runtime::Engine::specialize("0;", "shared-root.js").unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.execute(&script).unwrap();
    let value = vm.core.heap.alloc_string("host-owned".into());
    let root = vm.root(value);
    let module = trapping_i32_module();
    let trap = module.select_function(1).unwrap();
    assert!(module.select_function(2).is_none());
    assert!(Rc::ptr_eq(&module.module.program, &trap.module.program));
    for _ in 0..3 {
        assert_eq!(vm.execute_wasm_i32(&module, &[]).unwrap(), Some(42));
        assert_eq!(
            vm.execute_wasm_i32(&trap, &[]).unwrap_err().wasm_trap(),
            Some(quench_runtime::WasmTrap::Unreachable)
        );
        assert_eq!(vm.program_state.active_program, ProgramId::MAIN);
        assert!(vm.call_stack.frames.is_empty());
        assert_eq!(vm.program_state.programs.len(), 2);
        vm.collect_now(&script);
        assert_eq!(vm.root_value(root), Some(value));
        assert!(
            vm.core
                .heap
                .string(value)
                .is_some_and(|text| text.host_string() == "host-owned")
        );
    }
    // A deliberate new JS execution retains its existing reset contract.
    vm.execute(&script).unwrap();
    assert!(vm.root_value(root).is_none());
    assert_eq!(vm.program_state.programs.len(), 1);
    assert_eq!(vm.execute_wasm_i32(&module, &[]).unwrap(), Some(42));
    assert_eq!(vm.program_state.programs.len(), 2);
}

/// The i32 module the shared-root test runs, with its functions looked up by index.
fn trapping_i32_module() -> quench_runtime::wasm::WasmI32Function {
    let module = quench_runtime::Engine::lower_wasm_i32_module(
        "shared-entries",
        0,
        [
            (
                0,
                0,
                true,
                vec![Operator::I32Const { value: 42 }, Operator::End],
            ),
            (0, 0, true, vec![Operator::Unreachable, Operator::End]),
        ]
        .into_iter()
        .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap();
    module
}

#[test]
fn wasm_program_constants_remain_owned_across_registration_and_collection() {
    let make = |bits| {
        quench_runtime::Engine::lower_wasm_module(
            "constant-owner",
            0,
            [quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![quench_runtime::WasmType::I64],
                }),
                locals: vec![],
                operators: vec![Operator::I64Const { value: bits }, Operator::End]
                    .into_iter()
                    .map(Ok),
            }],
        )
        .unwrap()
    };
    let first = make(i64::MIN);
    let second = make(i64::MAX);
    let mut vm = Vm::new(quench_runtime::SystemHost);
    for _ in 0..3 {
        for (function, expected) in [(&first, i64::MIN), (&second, i64::MAX)] {
            assert_eq!(
                vm.execute_wasm(function, &[]).unwrap(),
                Some(quench_runtime::WasmValue::I64(expected))
            );
            vm.collect_now(function.residual());
        }
        assert_eq!(vm.program_state.programs.len(), 2);
        assert_eq!(vm.program_state.active_program, ProgramId::MAIN);
    }
}

/// Entry 0 increments mutable global 0 and returns it; entry 1 calls entry 0.
fn binding_owner_function() -> quench_runtime::WasmFunction {
    let signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I64],
    };
    quench_runtime::Engine::lower_wasm_module_with_globals(
        "binding-owners",
        0,
        [
            vec![
                Operator::GlobalGet { global_index: 0 },
                Operator::I64Const { value: 1 },
                Operator::I64Add,
                Operator::GlobalSet { global_index: 0 },
                Operator::GlobalGet { global_index: 0 },
                Operator::End,
            ],
            vec![Operator::Call { function_index: 0 }, Operator::End],
        ]
        .into_iter()
        .map(|operators| quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            locals: vec![],
            operators: operators.into_iter().map(Ok),
        }),
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmValue::I64(i64::MAX).into(),
            mutable: true,
        }],
    )
    .unwrap()
}

#[test]
fn wasm_instance_bindings_are_independent_traced_and_runtime_owned() {
    let function = binding_owner_function();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let first = vm.instantiate_wasm(&function).unwrap();
    let second = vm.instantiate_wasm(&function).unwrap();
    assert!(vm.execute_wasm(&function, &[]).is_err());
    assert_eq!(
        vm.invoke_wasm(&first, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I64(i64::MIN))
    );
    assert_eq!(
        vm.wasm_global(&second, 0).unwrap(),
        quench_runtime::WasmValue::I64(i64::MAX)
    );
    vm.collect_now(function.residual());
    assert_eq!(
        vm.wasm_global(&first, 0).unwrap(),
        quench_runtime::WasmValue::I64(i64::MIN)
    );
    assert_eq!(
        vm.wasm_global(&second, 0).unwrap(),
        quench_runtime::WasmValue::I64(i64::MAX)
    );
    assert_foreign_and_released_bindings_reject(&mut vm, &function, &first, &second);
}

/// Asserts that a foreign VM and a released instance reject the bindings, and that
/// collection keeps the surviving instance's global.
fn assert_foreign_and_released_bindings_reject(
    vm: &mut Vm,
    function: &quench_runtime::WasmFunction,
    first: &quench_runtime::WasmInstance,
    second: &quench_runtime::WasmInstance,
) {
    let mut foreign = Vm::new(quench_runtime::SystemHost);
    assert!(foreign.invoke_wasm(first, 0, &[]).is_err());
    assert!(vm.invoke_wasm(first, 2, &[]).is_err());
    assert!(vm.wasm_global(first, 1).is_err());
    assert_eq!(vm.program_state.programs.len(), 1);
    assert!(vm.release_root(first.environment));
    assert!(vm.invoke_wasm(first, 0, &[]).is_err());
    vm.collect_now(function.residual());
    assert_eq!(
        vm.wasm_global(second, 0).unwrap(),
        quench_runtime::WasmValue::I64(i64::MAX)
    );
}

#[test]
fn wasm_module_without_functions_has_bindings_but_no_executable_entry() {
    let module = quench_runtime::Engine::lower_wasm_module_definition::<
        std::iter::Empty<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
    >(
        "binding-only",
        [],
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmValue::I64(i64::MAX).into(),
            mutable: false,
        }],
    )
    .unwrap();
    assert!(module.program.functions.is_empty());
    assert!(module.function(0).is_none());
    assert!(module.program.validate().is_ok());
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    assert_eq!(
        vm.wasm_global(&instance, 0).unwrap(),
        quench_runtime::WasmValue::I64(i64::MAX)
    );
    assert!(vm.invoke_wasm(&instance, 0, &[]).is_err());
    assert!(vm.execute(module.residual()).is_err());
    vm.collect_now(module.residual());
    assert_eq!(
        vm.wasm_global(&instance, 0).unwrap(),
        quench_runtime::WasmValue::I64(i64::MAX)
    );
    assert_eq!(vm.program_state.programs.len(), 1);
    let mut invalid_script = module.residual().clone();
    invalid_script.kind = quench_runtime::bytecode::ProgramKind::Script;
    assert!(invalid_script.validate().is_err());
}

/// Asserts that a signature set with different functions cannot be attached to the registered
/// program `id`, which keeps the signatures of `function`.
fn assert_rebinding_rejected(vm: &mut Vm, id: ProgramId, function: &quench_runtime::WasmFunction) {
    let conflicting = Rc::new(
        quench_runtime::wasm::WasmSignatures::with_imports(
            "conflicting",
            &[],
            [quench_runtime::WasmCallableType::Embedded(
                quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![],
                },
            )],
            &quench_runtime::WasmTypes::default(),
        )
        .unwrap(),
    );
    assert!(
        !vm.program_state
            .programs
            .attach_wasm_signatures(id, &conflicting)
    );
    assert!(std::ptr::eq(
        vm.program_state
            .programs
            .wasm_function_signature(id, 0)
            .unwrap(),
        function.signature()
    ));
}

#[test]
fn wasm_program_signatures_share_module_authority_and_reject_rebinding() {
    let function = quench_runtime::Engine::lower_wasm_i32_function(
        "signature-owner",
        1,
        0,
        true,
        [Operator::LocalGet { local_index: 0 }, Operator::End]
            .into_iter()
            .map(Ok),
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let script = quench_runtime::Engine::specialize("void 0", "signature-host.js").unwrap();
    vm.execute(&script).unwrap();
    assert!(
        vm.program_state
            .programs
            .wasm_function_signature(ProgramId::MAIN, 0)
            .is_none()
    );
    let id = vm.register_wasm_program(&function.module).unwrap();
    assert!(std::ptr::eq(
        vm.program_state
            .programs
            .wasm_function_signature(id, 0)
            .unwrap(),
        function.signature()
    ));
    assert!(
        vm.program_state
            .programs
            .wasm_function_signature(id, 1)
            .is_none()
    );
    assert_eq!(vm.register_wasm_program(&function.module).unwrap(), id);
    assert_rebinding_rejected(&mut vm, id, &function);
    vm.collect_now(function.residual());
    assert_eq!(vm.execute_wasm_i32(&function, &[7]).unwrap(), Some(7));
    assert_eq!(vm.program_state.active_program, ProgramId::MAIN);
    assert_eq!(vm.program_state.programs.len(), 2);
}
