//! Wasm runtime tests: function import identity.

use super::*;

use quench_runtime::{
    Engine, WasmFunctionBody, WasmFunctionImport, WasmGlobal, WasmImportName, WasmSignature,
    WasmType, WasmValue,
};

/// The reference type of the importer's own module-zero function type, as a value type.
fn module_zero_reference() -> wasmparser::ValType {
    wasmparser::ValType::Ref(
        wasmparser::RefType::new(
            false,
            wasmparser::HeapType::Concrete(wasmparser::UnpackedIndex::Module(0)),
        )
        .unwrap(),
    )
}

fn identity_owner(signature: &WasmSignature) -> quench_runtime::WasmModule {
    let owner = Engine::lower_wasm_module_definition(
        "function-owner",
        [WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            locals: vec![],
            operators: vec![Operator::GlobalGet { global_index: 0 }, Operator::End]
                .into_iter()
                .map(Ok),
        }],
        &quench_runtime::WasmTypes::default(),
        &[WasmGlobal {
            initial: WasmValue::I64(i64::MAX).into(),
            mutable: false,
        }],
    )
    .unwrap();
    owner
}

fn identity_imports(signature: &WasmSignature) -> Vec<WasmFunctionImport> {
    let imports: Vec<_> = (0..3)
        .map(|index| WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            name: WasmImportName {
                index,
                module: "owner".into(),
                name: "get".into(),
            },
        })
        .collect();
    imports
}

fn identity_globals() -> Vec<WasmGlobal> {
    let mut globals = Vec::new();
    for operator in [
        Operator::RefFunc { function_index: 2 },
        Operator::RefFunc { function_index: 3 },
        Operator::GlobalGet { global_index: 0 },
        Operator::GlobalGet { global_index: 1 },
    ] {
        let expression = Engine::lower_wasm_constant_expression(
            "function-initializer-owner",
            WasmType::Reference {
                kind: quench_runtime::WasmReferenceKind::DeclaredFunction {
                    index: 0,
                    exact: true,
                },
                nullable: false,
            },
            &globals,
            [operator, Operator::End].into_iter().map(Ok),
        )
        .unwrap();
        globals.push(WasmGlobal {
            mutable: false,
            initial: quench_runtime::WasmGlobalInitializer::Expression(expression),
        });
    }
    globals
}

fn identity_entry_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::Block {
            blockty: wasmparser::BlockType::Type(wasmparser::ValType::Ref(
                wasmparser::RefType::FUNC,
            )),
        },
        Operator::RefFunc { function_index: 2 },
        Operator::BrOnNonNull { relative_depth: 0 },
        Operator::Unreachable,
        Operator::End,
        Operator::RefAsNonNull,
        Operator::Drop,
        Operator::RefFunc { function_index: 2 },
        Operator::LocalSet { local_index: 0 },
        Operator::LocalGet { local_index: 0 },
        Operator::ReturnCallRef { type_index: 0 },
        Operator::End,
    ]
}

fn identity_tail_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::ReturnCallRef { type_index: 0 },
        Operator::End,
    ]
}

fn identity_types() -> quench_runtime::WasmTypes {
    quench_runtime::WasmTypes::from_functions([
        wasmparser::FuncType::new([], [wasmparser::ValType::I64]),
        wasmparser::FuncType::new([], [module_zero_reference()]),
        wasmparser::FuncType::new([module_zero_reference()], [wasmparser::ValType::I64]),
    ])
}

fn identity_importer(signature: WasmSignature) -> quench_runtime::WasmModule {
    let globals = identity_globals();
    let imports = identity_imports(&signature);
    Engine::lower_wasm_module_with_imports(
        "function-importer",
        [
            WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature),
                locals: vec![module_zero_reference()],
                operators: identity_entry_operators().into_iter().map(Ok),
            },
            WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Declared(1),
                locals: vec![],
                operators: vec![Operator::RefFunc { function_index: 2 }, Operator::End]
                    .into_iter()
                    .map(Ok),
            },
            WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Declared(2),
                locals: vec![],
                operators: identity_tail_operators().into_iter().map(Ok),
            },
        ],
        &identity_types(),
        &globals,
        &[],
        &[],
        &[],
        &[],
        &imports,
    )
    .unwrap()
}

fn identity_corrupt_program(
    importer: &quench_runtime::WasmModule,
) -> quench_runtime::ResidualProgram {
    let mut corrupt = (*importer.program).clone();
    let reference = corrupt.functions[0]
        .code
        .iter_mut()
        .find(|instruction| instruction.op() == quench_runtime::bytecode::Op::WasmRefFunc)
        .unwrap();
    // Its registers stay, so the function's liveness claims still hold.
    *reference = quench_runtime::bytecode::Instr::new(
        quench_runtime::bytecode::Op::WasmRefFunc,
        reference.a(),
        reference.b(),
        reference.c(),
        9,
    );
    // Residual validation knows the operand layout; pool attachment owns source indices.
    assert_eq!(corrupt.validate(), Ok(()));
    corrupt
}

fn identity_reject_corrupt(importer: &quench_runtime::WasmModule) {
    let corrupt = identity_corrupt_program(importer);
    let mut signature_validation_vm = Vm::new(quench_runtime::SystemHost);
    let rejected = signature_validation_vm
        .programs
        .insert_shared(Rc::new(corrupt))
        .unwrap();
    assert!(
        !signature_validation_vm
            .programs
            .attach_wasm_signatures(rejected, &importer.signatures)
    );
}

fn identity_reload(importer: quench_runtime::WasmModule) -> quench_runtime::WasmModule {
    let path = std::env::temp_dir().join(format!(
        "quench-wasm-function-imports-{}.qvm",
        std::process::id()
    ));
    importer.residual().write_binary(&path).unwrap();
    let residual = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let importer = quench_runtime::WasmModule {
        program: Rc::new(residual),
        ..importer
    };
    importer
}

fn identity_second(
    vm: &mut Vm,
    importer: &quench_runtime::WasmModule,
    function: Value,
    handle: quench_runtime::RootId,
) -> (quench_runtime::WasmInstance, Value) {
    let second = vm
        .instantiate_wasm_module_with_imports(&importer, &[handle; 3])
        .unwrap();
    for index in 0..3 {
        assert_eq!(vm.wasm_function(&second, index).unwrap(), function);
    }
    let local_function = vm.wasm_function(&second, 3).unwrap();
    for index in [0, 2] {
        assert_eq!(
            vm.wasm_global(&second, index).unwrap(),
            WasmValue::FuncRef(function)
        );
    }
    for index in [1, 3] {
        assert_eq!(
            vm.wasm_global(&second, index).unwrap(),
            WasmValue::FuncRef(local_function)
        );
    }
    (second, local_function)
}

fn identity_release_and_invoke(
    vm: &mut Vm,
    importer: &quench_runtime::WasmModule,
    first: &quench_runtime::WasmInstance,
    owner_env: Value,
    handle: quench_runtime::RootId,
    second: &quench_runtime::WasmInstance,
    function: Value,
) {
    assert!(vm.release_root(first.environment));
    assert!(vm.release_root(handle));
    vm.collect_now(importer.residual());
    assert!(vm.core.heap.is_live(owner_env));
    assert_eq!(
        vm.invoke_wasm(&second, 0, &[]).unwrap(),
        Some(WasmValue::I64(i64::MAX))
    );
    assert_eq!(
        vm.invoke_wasm(&second, 3, &[]).unwrap(),
        Some(WasmValue::I64(i64::MAX))
    );
    assert_eq!(
        vm.invoke_wasm(&second, 4, &[]).unwrap(),
        Some(WasmValue::FuncRef(function))
    );
    assert_eq!(
        vm.invoke_wasm(&second, 5, &[WasmValue::FuncRef(function)])
            .unwrap(),
        Some(WasmValue::I64(i64::MAX))
    );
    assert!(
        vm.invoke_wasm(&second, 5, &[WasmValue::FuncRef(Value::NULL)])
            .is_err()
    );
}

fn identity_third(
    vm: &mut Vm,
    importer: &quench_runtime::WasmModule,
    second: &quench_runtime::WasmInstance,
    function: Value,
    local_function: Value,
) -> (quench_runtime::WasmInstance, quench_runtime::RootId) {
    let wrong_signature = vm.wasm_function(&second, 4).unwrap();
    assert!(
        vm.invoke_wasm(&second, 5, &[WasmValue::FuncRef(wrong_signature)])
            .is_err()
    );
    assert_eq!(vm.program_state.active_program, ProgramId::MAIN);
    let reference = vm.wasm_function(&second, 2).unwrap();
    let imported_handle = vm.root(reference);
    let third = vm
        .instantiate_wasm_module_with_imports(&importer, &[imported_handle; 3])
        .unwrap();
    assert_eq!(vm.wasm_function(&third, 1).unwrap(), function);
    let third_function = vm.wasm_function(&third, 3).unwrap();
    assert_ne!(third_function, local_function);
    assert_eq!(
        vm.wasm_global(&third, 3).unwrap(),
        WasmValue::FuncRef(third_function)
    );
    (third, imported_handle)
}

fn identity_mismatch() -> quench_runtime::WasmModule {
    let mismatch = Engine::lower_wasm_module_with_imports::<
        std::iter::Empty<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
    >(
        "signature-mismatch",
        [],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(WasmSignature {
                params: vec![],
                results: vec![WasmType::I32],
            }),
            name: WasmImportName {
                index: 0,
                module: "owner".into(),
                name: "get".into(),
            },
        }],
    )
    .unwrap();
    mismatch
}

fn identity_mismatch_checks(
    vm: &mut Vm,
    importer: &quench_runtime::WasmModule,
    imported_handle: quench_runtime::RootId,
) {
    let mismatch = identity_mismatch();
    let roots = vm.core.heap.root_count_for_test();
    assert!(
        vm.instantiate_wasm_module_with_imports(&mismatch, &[imported_handle])
            .err()
            .unwrap()
            .wasm_link_error()
            .is_some()
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert!(vm.release_root(imported_handle));
    assert!(
        vm.instantiate_wasm_module_with_imports(&importer, &[imported_handle; 3])
            .err()
            .unwrap()
            .wasm_link_error()
            .is_some()
    );
}

#[test]
fn serialized_function_imports_preserve_identity_capture_and_index_domains_through_gc() {
    let signature = WasmSignature {
        params: vec![],
        results: vec![WasmType::I64],
    };
    let owner = identity_owner(&signature);
    let importer = identity_importer(signature);
    assert_eq!(importer.program.function_count(), 3);
    assert_eq!(importer.signatures.function_count(), 6);
    let importer = identity_reload(importer);
    let mut vm = Vm::new(quench_runtime::SystemHost);
    identity_reject_corrupt(&importer);
    let first = vm.instantiate_wasm_module(&owner).unwrap();
    let owner_env = vm.root_value(first.environment).unwrap();
    let function = vm.wasm_function(&first, 0).unwrap();
    let handle = vm.root(function);
    let (second, local_function) = identity_second(&mut vm, &importer, function, handle);
    identity_release_and_invoke(
        &mut vm, &importer, &first, owner_env, handle, &second, function,
    );
    let (third, imported_handle) =
        identity_third(&mut vm, &importer, &second, function, local_function);
    assert!(vm.release_root(second.environment));
    vm.collect_now(importer.residual());
    assert_eq!(
        vm.invoke_wasm(&third, 3, &[]).unwrap(),
        Some(WasmValue::I64(i64::MAX))
    );
    identity_mismatch_checks(&mut vm, &importer, imported_handle);
    assert!(vm.release_root(third.environment));
    vm.collect_now(importer.residual());
    assert!(!vm.core.heap.is_live(owner_env));
    assert!(!vm.core.heap.is_live(function));
}
