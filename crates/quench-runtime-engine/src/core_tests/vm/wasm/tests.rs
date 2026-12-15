use super::*;
use crate::ext_traits::*;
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
fn assert_unreachable_trap(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
}

/// A function body of the embedded type `ty` with no locals, running `operators`.
fn embedded_body(
    ty: quench_runtime::WasmSignature,
    operators: Vec<Operator<'static>>,
) -> quench_runtime::WasmFunctionBody<
    std::vec::IntoIter<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
> {
    quench_runtime::WasmFunctionBody {
        ty: quench_runtime::WasmCallableType::Embedded(ty),
        locals: vec![],
        operators: operators
            .into_iter()
            .map(Ok)
            .collect::<Vec<_>>()
            .into_iter(),
    }
}

/// A fixed-size `funcref` table of `size` entries, each initialized to function 0.
fn funcref_table(size: u64) -> quench_runtime::WasmTable {
    quench_runtime::WasmTable {
        ty: wasmparser::TableType {
            element_type: wasmparser::RefType::FUNCREF,
            table64: false,
            initial: size,
            maximum: Some(size),
            shared: false,
        },
        initializer: quench_runtime::WasmReferenceInitializer::Function(0).into(),
    }
}

/// An element segment writing `functions` into table 0 from index 0.
fn active_function_element(functions: &[u32]) -> quench_runtime::WasmElement {
    quench_runtime::WasmElement {
        mode: quench_runtime::WasmElementMode::Active {
            table: 0,
            offset: quench_runtime::WasmValue::I32(0).into(),
        },
        element_type: wasmparser::RefType::FUNCREF,
        items: functions
            .iter()
            .map(|&function| quench_runtime::WasmReferenceInitializer::Function(function))
            .collect::<Vec<_>>()
            .into(),
    }
}

/// A memory argument in memory 0: `align` and `max_align` are log2 byte counts, `offset` is the
/// byte offset of the access.
fn memarg(align: u8, max_align: u8, offset: u64) -> wasmparser::MemArg {
    wasmparser::MemArg {
        align,
        max_align,
        offset,
        memory: 0,
    }
}

/// The signature of a function with no parameters and one `i32` result.
fn i32_result_signature() -> quench_runtime::WasmSignature {
    quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I32],
    }
}

/// A VM in compiled mode with `module` instantiated.
fn compiled_instance(module: &quench_runtime::WasmModule) -> (Vm, quench_runtime::WasmInstance) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(module).unwrap();
    (vm, instance)
}

/// The callee bodies of the root-first hot fallback fixture: `(params, locals, result, operators)`.
fn hot_fallback_callees() -> [(u16, u16, bool, Vec<Operator<'static>>); 3] {
    [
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
}

/// The operators of a counted loop of `iterations` passes: each pass pushes the two values `pass`
/// leaves and adds them into local 1, and local 0 counts down to zero. The function returns local 1.
fn counted_sum_loop(iterations: i32, pass: [Operator<'static>; 2]) -> Vec<Operator<'static>> {
    let mut operators = vec![
        Operator::I32Const { value: iterations },
        Operator::LocalSet { local_index: 0 },
        Operator::I32Const { value: 0 },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
    ];
    operators.extend(pass);
    operators.extend([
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
    ]);
    operators
}

fn root_first_hot_fallback_fixture() -> quench_runtime::WasmI32Function {
    // A counted loop calling function 1 with the root running hot first.
    let root = counted_sum_loop(
        40,
        [
            Operator::LocalGet { local_index: 1 },
            Operator::Call { function_index: 1 },
        ],
    );
    let bodies = std::iter::once((0, 2, true, root)).chain(hot_fallback_callees());
    quench_runtime::Engine::lower_wasm_i32_module(
        "compiled-wasm-root-first-hot-callee",
        0,
        bodies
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
) -> Option<quench_runtime::WasmValue> {
    let mut operators = link_list_operators();
    operators.extend(walk);
    operators.extend([Operator::LocalGet { local_index: 2 }, Operator::End]);
    let module = lower_walk_list_module(name, operators);
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    // Selective mode: no eager artifact.
    vm.programs.set_compiled(program, None);
    vm.invoke_wasm(&instance, 0, &[quench_runtime::WasmValue::I32(nodes)])
        .unwrap()
}

/// Links the list words from `LIST_HEAD` and leaves local 1 at `LIST_HEAD` for the walk.
fn link_list_operators() -> Vec<Operator<'static>> {
    const WORD: i32 = 4;
    const LIST_HEAD: i32 = WORD;
    vec![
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
        Operator::I32Store {
            memarg: memarg(2, 2, 0),
        },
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
        Operator::I32Store {
            memarg: memarg(2, 2, 0),
        },
        Operator::I32Const { value: LIST_HEAD },
        Operator::LocalSet { local_index: 1 },
    ]
}

fn lower_walk_list_module(
    name: &str,
    operators: Vec<Operator<'static>>,
) -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_state(
        name,
        [quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                params: vec![quench_runtime::WasmType::I32],
                results: vec![quench_runtime::WasmType::I32],
            }),
            locals: vec![wasmparser::ValType::I32; 3],
            operators: operators.into_iter().map(Ok),
        }],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[quench_runtime::WasmMemory {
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
    .unwrap()
}
