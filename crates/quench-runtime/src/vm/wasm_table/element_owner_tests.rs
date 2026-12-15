use super::tests::embedded_body;
use super::*;
use crate::{
    Engine, WasmElement, WasmElementMode, WasmFunctionBody, WasmGlobal, WasmReferenceInitializer,
    WasmSignature, WasmType, WasmValue,
};
use wasmparser::{BinaryReaderError, Operator, RefType};

fn owner_tables() -> [crate::WasmTable; 1] {
    [crate::WasmTable {
        ty: wasmparser::TableType {
            element_type: RefType::FUNCREF,
            table64: true,
            initial: 2,
            maximum: Some(3),
            shared: false,
        },
        initializer: WasmReferenceInitializer::Function(0).into(),
    }]
}

fn owner_elements() -> [WasmElement; 3] {
    [
        WasmElement {
            mode: WasmElementMode::Active {
                table: 0,
                offset: WasmValue::I64(0).into(),
            },
            element_type: RefType::FUNCREF,
            items: vec![WasmReferenceInitializer::Function(0)].into(),
        },
        WasmElement {
            mode: WasmElementMode::Passive,
            element_type: RefType::FUNCREF,
            items: vec![WasmReferenceInitializer::Function(0)].into(),
        },
        WasmElement {
            mode: WasmElementMode::Declared,
            element_type: RefType::FUNCREF,
            items: vec![WasmReferenceInitializer::Function(0)].into(),
        },
    ]
}

/// The three function bodies of the owner program.
fn owner_bodies() -> [WasmFunctionBody<
    impl IntoIterator<Item = Result<Operator<'static>, BinaryReaderError>> + Clone,
>; 3] {
    [
        embedded_body(
            WasmSignature {
                params: vec![],
                results: vec![WasmType::I32],
            },
            vec![Operator::GlobalGet { global_index: 0 }, Operator::End],
        ),
        embedded_body(
            WasmSignature {
                params: vec![WasmType::I64],
                results: vec![WasmType::I32],
            },
            vec![
                Operator::LocalGet { local_index: 0 },
                Operator::TableGet { table: 0 },
                Operator::RefCastNonNull {
                    hty: wasmparser::HeapType::Exact(wasmparser::UnpackedIndex::Module(0)),
                },
                Operator::CallRef { type_index: 0 },
                Operator::End,
            ],
        ),
        embedded_body(
            WasmSignature {
                params: vec![],
                results: vec![],
            },
            vec![Operator::ElemDrop { elem_index: 1 }, Operator::End],
        ),
    ]
}

/// The owner module, round-tripped through the binary format.
fn owner_module() -> crate::WasmModule {
    let module = Engine::lower_wasm_module_with_elements(
        "element-owner",
        owner_bodies(),
        &crate::WasmTypes::from_functions([wasmparser::FuncType::new(
            [],
            [wasmparser::ValType::I32],
        )]),
        &[WasmGlobal {
            initial: WasmValue::I32(17).into(),
            mutable: true,
        }],
        &[],
        &[],
        &owner_tables(),
        &owner_elements(),
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!(
        "quench-wasm-elements-owner-{}.qvm",
        std::process::id()
    ));
    module.residual().write_binary(&path).unwrap();
    let program = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    crate::WasmModule {
        program: Rc::new(program),
        ..module
    }
}

/// The module of a different program, which interns its types in a different order.
fn foreign_module() -> crate::WasmModule {
    Engine::lower_wasm_module_definition(
        "foreign-type-order",
        [
            embedded_body(
                WasmSignature {
                    params: vec![],
                    results: vec![WasmType::F64],
                },
                vec![
                    Operator::F64Const {
                        value: wasmparser::Ieee64::from(0.0),
                    },
                    Operator::End,
                ],
            ),
            embedded_body(
                WasmSignature {
                    params: vec![],
                    results: vec![WasmType::I32],
                },
                vec![Operator::I32Const { value: 44 }, Operator::End],
            ),
            embedded_body(
                WasmSignature {
                    params: vec![],
                    results: vec![WasmType::FUNCREF],
                },
                vec![Operator::RefFunc { function_index: 1 }, Operator::End],
            ),
        ],
        &crate::WasmTypes::default(),
        &[],
    )
    .unwrap()
}

/// Calling function 1 of `instance` with `index` returns `expected`.
fn assert_second_reads(vm: &mut Vm, instance: &crate::WasmInstance, index: i64, expected: i32) {
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[WasmValue::I64(index)])
            .unwrap(),
        Some(WasmValue::I32(expected))
    );
}

/// The table slot of the passive element segment holds `first_table`'s function 0, and the
/// environment slots the element segment do not name are undefined.
fn assert_passive_segment_holds_function(
    vm: &mut Vm,
    first_env: Value,
    first_table: Value,
    passive: Value,
) -> Value {
    assert_eq!(
        vm.heap.environment_slot(first_env, 2),
        Some(Value::UNDEFINED)
    );
    assert_eq!(
        vm.heap.environment_slot(first_env, 4),
        Some(Value::UNDEFINED)
    );
    let function = vm.wasm_table_get(first_table, 0).unwrap();
    assert_eq!(vm.wasm_table_get(first_table, 1).unwrap(), function);
    assert!(
        matches!(vm.heap.get(passive), Some(Cell::WasmElements(values)) if values.as_slice() == [function])
    );
    function
}

/// A closure of a foreign program keeps its own environment while the second instance's table
/// holds it, and is collected once the table lets go.
fn assert_foreign_closure_keeps_its_environment(
    vm: &mut Vm,
    module: &crate::WasmModule,
    second: &crate::WasmInstance,
    second_table: Value,
) {
    let foreign_instance = vm.instantiate_wasm_module(&foreign_module()).unwrap();
    let foreign_env = vm.root_value(foreign_instance.environment).unwrap();
    let WasmValue::FuncRef(foreign_function) =
        vm.invoke_wasm(&foreign_instance, 2, &[]).unwrap().unwrap()
    else {
        panic!()
    };
    vm.wasm_table_fill(second_table, 1, foreign_function, 1)
        .unwrap();
    assert_eq!(
        vm.invoke_wasm(second, 1, &[WasmValue::I64(1)]).unwrap(),
        Some(WasmValue::I32(44))
    );
    assert!(vm.release_root(foreign_instance.environment));
    vm.collect_now(module.residual());
    assert!(vm.heap.is_live(foreign_env));
    vm.wasm_table_fill(second_table, 1, Value::NULL, 1).unwrap();
    vm.collect_now(module.residual());
    assert!(!vm.heap.is_live(foreign_env));
    assert!(!vm.heap.is_live(foreign_function));
}

/// The first reference cast of function 1, and that instruction.
fn ref_cast_site(program: &ResidualProgram) -> (usize, crate::bytecode::WideInstruction) {
    let function = &program.functions[1];
    let target = function
        .code
        .iter()
        .position(|instruction| instruction.op().is_wasm_ref_cast())
        .unwrap();
    (target, function.code[target].as_wide())
}

/// A ref cast to a type the module never declares is rejected at instantiation.
fn assert_undeclared_ref_cast_rejected(
    vm: &mut Vm,
    module: &crate::WasmModule,
    target: usize,
    original: crate::bytecode::WideInstruction,
) {
    let mut invalid = (*module.program).clone();
    let function = &mut invalid.functions[1];
    function.code[target] = Instr::wide(function.wide.len()).unwrap();
    function.wide.push(crate::bytecode::WideInstruction::new(
        Op::WasmRefCast,
        original.result_register().raw(),
        original.register_b().raw(),
        0,
        crate::wasm::reference::ReferenceTarget::from_type(
            wasmparser::RefType::new(
                false,
                wasmparser::HeapType::Concrete(wasmparser::UnpackedIndex::Module(
                    module
                        .signatures
                        .declarations
                        .groups()
                        .iter()
                        .map(Vec::len)
                        .sum::<usize>() as u32,
                )),
            )
            .unwrap(),
        )
        .unwrap()
        .tag(),
    ));
    let invalid = crate::WasmModule {
        program: Rc::new(invalid),
        ..module.clone()
    };
    assert!(vm.instantiate_wasm_module(&invalid).is_err());
}

/// Descriptor operations without a declared descriptor relationship are rejected at
/// instantiation.
fn assert_descriptor_operations_rejected(
    vm: &mut Vm,
    module: &crate::WasmModule,
    target: usize,
    original: crate::bytecode::WideInstruction,
) {
    for op in [Op::WasmDescriptorTest, Op::WasmDescriptorCast] {
        let mut invalid = (*module.program).clone();
        let function = &mut invalid.functions[1];
        function.code[target] = Instr::wide(function.wide.len()).unwrap();
        function.wide.push(crate::bytecode::WideInstruction::new(
            op,
            original.result_register().raw(),
            original.register_b().raw(),
            original.register_b().raw(),
            crate::wasm::reference::ReferenceTarget::from_type(wasmparser::RefType::STRUCTREF)
                .unwrap()
                .tag(),
        ));
        // Encoding and operands are valid; module admission must still reject
        // descriptor operations without a declared descriptor relationship.
        assert!(invalid.validate().is_ok());
        let invalid = crate::WasmModule {
            program: Rc::new(invalid),
            ..module.clone()
        };
        assert!(vm.instantiate_wasm_module(&invalid).is_err());
    }
}

#[test]
fn serialized_elements_preserve_foreign_capture_ownership_and_reject_unregistered_type_facts() {
    let module = owner_module();
    let mut vm = Vm::new(crate::SystemHost);
    let first = vm.instantiate_wasm_module(&module).unwrap();
    let second = vm.instantiate_wasm_module(&module).unwrap();
    let first_env = vm.root_value(first.environment).unwrap();
    let second_env = vm.root_value(second.environment).unwrap();
    let first_table = vm.heap.environment_slot(first_env, 1).unwrap();
    let second_table = vm.heap.environment_slot(second_env, 1).unwrap();
    let passive = vm.heap.environment_slot(first_env, 3).unwrap();
    let function = assert_passive_segment_holds_function(&mut vm, first_env, first_table, passive);
    vm.wasm_table_init(second_table, passive, 1, 0, 1).unwrap();
    let binding = vm.heap.environment_slot(first_env, 0).unwrap();
    vm.wasm_global_store(binding, Value::integer(23)).unwrap();
    assert_second_reads(&mut vm, &second, 0, 17);
    assert_second_reads(&mut vm, &second, 1, 23);
    assert!(vm.release_root(first.environment));
    vm.collect_now(module.residual());
    assert!(vm.heap.is_live(first_env));
    assert_second_reads(&mut vm, &second, 1, 23);
    vm.invoke_wasm(&second, 2, &[]).unwrap();
    assert_eq!(
        vm.heap.environment_slot(second_env, 3),
        Some(Value::UNDEFINED)
    );
    vm.wasm_table_fill(second_table, 1, Value::NULL, 1).unwrap();
    vm.collect_now(module.residual());
    assert!(!vm.heap.is_live(first_env));
    assert!(!vm.heap.is_live(passive));
    assert!(!vm.heap.is_live(function));
    // A foreign closure keeps its own environment, and types compare by shape.
    assert_foreign_closure_keeps_its_environment(&mut vm, &module, &second, second_table);
    let (target, original) = ref_cast_site(&module.program);
    assert_undeclared_ref_cast_rejected(&mut vm, &module, target, original);
    assert_descriptor_operations_rejected(&mut vm, &module, target, original);
    assert!(vm.release_root(second.environment));
    vm.collect_now(module.residual());
    assert!(!vm.heap.is_live(second_env));
}
