use super::*;
use wasmparser::Operator;
mod fallback_entries;
mod function_import_identity;
mod import_roots;
mod indirect_call_memory;
mod indirect_call_signatures;
mod indirect_target_reuse;
mod indirect_target_tiering;
mod instance_bindings;
mod jit_entry;
mod loop_safepoints;
mod memory_bounds;
mod root_selection;
mod selective_tiering;
mod serialized_bindings;
mod simd_and_vectors;
mod traps;

/// Asserts that entry 1 of `instance` traps `unreachable`.
fn assert_unreachable_trap(vm: &mut Vm, instance: &crate::WasmInstance) {
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[]).unwrap_err().wasm_trap(),
        Some(crate::WasmTrap::Unreachable)
    );
}

/// A function body of the embedded type `ty` with no locals, running `operators`.
fn embedded_body(
    ty: crate::WasmSignature,
    operators: Vec<Operator<'static>>,
) -> crate::WasmFunctionBody<
    std::vec::IntoIter<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
> {
    crate::WasmFunctionBody {
        ty: crate::WasmCallableType::Embedded(ty),
        locals: vec![],
        operators: operators
            .into_iter()
            .map(Ok)
            .collect::<Vec<_>>()
            .into_iter(),
    }
}

/// A fixed-size `funcref` table of `size` entries, each initialized to function 0.
fn funcref_table(size: u64) -> crate::WasmTable {
    crate::WasmTable {
        ty: wasmparser::TableType {
            element_type: wasmparser::RefType::FUNCREF,
            table64: false,
            initial: size,
            maximum: Some(size),
            shared: false,
        },
        initializer: crate::WasmReferenceInitializer::Function(0).into(),
    }
}

/// An element segment writing `functions` into table 0 from index 0.
fn active_function_element(functions: &[u32]) -> crate::WasmElement {
    crate::WasmElement {
        mode: crate::WasmElementMode::Active {
            table: 0,
            offset: crate::WasmValue::I32(0).into(),
        },
        element_type: wasmparser::RefType::FUNCREF,
        items: functions
            .iter()
            .map(|&function| crate::WasmReferenceInitializer::Function(function))
            .collect::<Vec<_>>()
            .into(),
    }
}

/// The signature of a function with no parameters and one `i32` result.
fn i32_result_signature() -> crate::WasmSignature {
    crate::WasmSignature {
        params: vec![],
        results: vec![crate::WasmType::I32],
    }
}

/// A VM in compiled mode with `module` instantiated.
fn compiled_instance(module: &crate::WasmModule) -> (Vm, crate::WasmInstance) {
    let mut vm = Vm::new(crate::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(module).unwrap();
    (vm, instance)
}

fn root_first_hot_fallback_fixture() -> crate::WasmI32Function {
    let root = vec![
        Operator::I32Const { value: 40 },
        Operator::LocalSet { local_index: 0 },
        Operator::I32Const { value: 0 },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 1 },
        Operator::Call { function_index: 1 },
        Operator::I32Add,
        Operator::LocalSet { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: -1 },
        Operator::I32Add,
        Operator::LocalTee { local_index: 0 },
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        Operator::LocalGet { local_index: 1 },
        Operator::End,
    ];
    crate::Engine::lower_wasm_i32_module(
        "compiled-wasm-root-first-hot-callee",
        0,
        [
            (0, 2, true, root),
            (
                0,
                0,
                true,
                vec![Operator::Call { function_index: 2 }, Operator::End],
            ),
            (
                0,
                0,
                true,
                vec![Operator::Call { function_index: 3 }, Operator::End],
            ),
            (
                0,
                0,
                true,
                vec![Operator::I32Const { value: 42 }, Operator::End],
            ),
        ]
        .into_iter()
        .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap()
}

/// Builds a list of `nodes` words from `LIST_HEAD`, each holding the next one's address
/// and the last zero, then runs `walk` over it (locals: 0 the node count, 1 the address,
/// 2 and 3 the walk's) and returns local 2: run in a selective
/// module, whose lane run raises the floor (`Vm::credits_backedges_in_lane`), so every
/// backward jump takes the safepoint.
fn walk_list_at_safepoints(
    name: &str,
    nodes: i32,
    walk: Vec<Operator<'static>>,
) -> Option<crate::WasmValue> {
    const WORD: i32 = 4;
    const LIST_HEAD: i32 = WORD;
    let memarg = wasmparser::MemArg {
        align: 2,
        max_align: 2,
        offset: 0,
        memory: 0,
    };
    let mut operators = vec![
        Operator::I32Const { value: LIST_HEAD },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        // [address] = address + WORD, up to the last node.
        Operator::LocalGet { local_index: 1 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Const { value: WORD },
        Operator::I32Add,
        Operator::I32Store { memarg },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Const { value: WORD },
        Operator::I32Add,
        Operator::LocalTee { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: WORD },
        Operator::I32Mul,
        Operator::I32LtU,
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        // The last node ends the list.
        Operator::LocalGet { local_index: 1 },
        Operator::I32Const { value: 0 },
        Operator::I32Store { memarg },
        Operator::I32Const { value: LIST_HEAD },
        Operator::LocalSet { local_index: 1 },
    ];
    operators.extend(walk);
    operators.extend([Operator::LocalGet { local_index: 2 }, Operator::End]);
    let module = lower_walk_list_module(name, operators);
    let mut vm = Vm::new(crate::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    // Selective mode: no eager artifact.
    vm.programs.set_compiled(program, None);
    vm.invoke_wasm(&instance, 0, &[crate::WasmValue::I32(nodes)])
        .unwrap()
}

fn lower_walk_list_module(name: &str, operators: Vec<Operator<'static>>) -> crate::WasmModule {
    let module = crate::Engine::lower_wasm_module_with_state(
        name,
        [crate::WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(crate::WasmSignature {
                params: vec![crate::WasmType::I32],
                results: vec![crate::WasmType::I32],
            }),
            locals: vec![wasmparser::ValType::I32; 3],
            operators: operators.into_iter().map(Ok),
        }],
        &crate::WasmTypes::default(),
        &[],
        &[crate::WasmMemory {
            ty: wasmparser::MemoryType {
                initial: 1,
                maximum: Some(1),
                memory64: false,
                shared: false,
                page_size_log2: None,
            },
            import: None,
        }],
        &[],
    )
    .unwrap();
    module
}

const WALK_MEMARG: wasmparser::MemArg = wasmparser::MemArg {
    align: 2,
    max_align: 2,
    offset: 0,
    memory: 0,
};
