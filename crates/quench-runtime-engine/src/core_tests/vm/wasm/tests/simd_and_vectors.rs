//! Wasm runtime tests: simd and vectors.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

/// A `v128` access at `offset`.
fn vector_memarg(offset: u64) -> wasmparser::MemArg {
    wasmparser::MemArg {
        align: 0,
        max_align: 4,
        offset,
        memory: 0,
    }
}

/// A 32-bit access at `offset`.
fn word_memarg(offset: u64) -> wasmparser::MemArg {
    wasmparser::MemArg {
        align: 2,
        max_align: 2,
        offset,
        memory: 0,
    }
}

/// The signature of `params` i32 parameters, with one i32 result when `result` is set.
fn i32_signature(params: usize, result: bool) -> quench_runtime::WasmSignature {
    quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I32; params],
        results: if result {
            vec![quench_runtime::WasmType::I32]
        } else {
            vec![]
        },
    }
}

/// Source words written before the SIMD function runs.
const SIMD_WORDS: i32 = 16;
/// Where the SIMD function's source vectors start.
const SIMD_SOURCE: i32 = 64;
/// Where the SIMD function stores its combination.
const SIMD_TARGET: i32 = 128;

/// The i32 arguments of `values`.
fn i32_values(values: &[i32]) -> Vec<quench_runtime::WasmValue> {
    values
        .iter()
        .map(|value| quench_runtime::WasmValue::I32(*value))
        .collect()
}

/// Lowers `entry` as function 0, with `entry_params` i32 parameters and no result, next
/// to the word store (function 1) and word load (function 2) the tests call.
fn lower_with_word_helpers(
    name: &str,
    entry: Vec<Operator<'static>>,
    entry_params: usize,
) -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_state(
        name,
        [
            embedded_body(i32_signature(entry_params, false), entry),
            embedded_body(i32_signature(2, false), word_store_operators()),
            embedded_body(i32_signature(1, true), word_load_operators()),
        ],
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

/// Stores its second parameter as a word at its first.
fn word_store_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Store {
            memarg: word_memarg(0),
        },
        Operator::End,
    ]
}

/// Loads the word at its parameter.
fn word_load_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::I32Load {
            memarg: word_memarg(0),
        },
        Operator::End,
    ]
}

/// The shuffle lanes of the SIMD combination.
fn simd_shuffle_lanes() -> [u8; 16] {
    let mut lanes = [0u8; 16];
    for (index, lane) in lanes.iter_mut().enumerate() {
        *lane = (index as u8 * 7) % 32;
    }
    lanes
}

/// simd(source, target, shift): the combination stored at target, a lane after it.
fn simd_combination_operators() -> Vec<Operator<'static>> {
    let mut operators = simd_lane_operators();
    operators.extend(simd_kernel_operators());
    operators
}

/// The i64x2 lane arithmetic, the shuffle and the xor of the SIMD combination.
fn simd_lane_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(0),
        },
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(16),
        },
        Operator::I64x2Add,
        Operator::LocalGet { local_index: 2 },
        Operator::I64x2Shl,
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(0),
        },
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(16),
        },
        Operator::I8x16Shuffle {
            lanes: simd_shuffle_lanes(),
        },
        Operator::V128Xor,
    ]
}

/// The extending multiply, i32x4 multiply and popcount kernels, then the store and the
/// extracted lane of the SIMD combination.
fn simd_kernel_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(0),
        },
        Operator::I64x2ExtMulLowI32x4U,
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(16),
        },
        Operator::I32x4Mul,
        Operator::I8x16Popcnt,
        Operator::V128Store {
            memarg: vector_memarg(0),
        },
        Operator::LocalGet { local_index: 1 },
        Operator::LocalGet { local_index: 1 },
        Operator::V128Load {
            memarg: vector_memarg(0),
        },
        Operator::I32x4ExtractLane { lane: 2 },
        Operator::I32Store {
            memarg: word_memarg(16),
        },
        Operator::End,
    ]
}

/// Writes the source vectors that the SIMD function combines.
fn write_simd_source(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    for index in 0..SIMD_WORDS {
        let value = (index + 1).wrapping_mul(0x9E37_79B9_u32 as i32);
        vm.invoke_wasm(
            instance,
            1,
            &[
                quench_runtime::WasmValue::I32(SIMD_SOURCE + index * 4),
                quench_runtime::WasmValue::I32(value),
            ],
        )
        .unwrap();
    }
}

/// The five words the SIMD function left at its target.
fn read_simd_target(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
) -> Vec<Option<quench_runtime::WasmValue>> {
    (0..5)
        .map(|index| {
            vm.invoke_wasm(
                instance,
                2,
                &[quench_runtime::WasmValue::I32(SIMD_TARGET + index * 4)],
            )
            .unwrap()
        })
        .collect()
}

/// Runs the SIMD function over the same memory in `mode` with `shift`. Returns the five
/// words it left at the target, and whether it ran natively.
fn run_simd_module(
    module: &quench_runtime::WasmModule,
    mode: quench_runtime::ExecutionMode,
    shift: i32,
) -> (Vec<Option<quench_runtime::WasmValue>>, bool) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(mode);
    let instance = vm.instantiate_wasm_module(module).unwrap();
    write_simd_source(&mut vm, &instance);
    vm.invoke_wasm(
        &instance,
        0,
        &[
            quench_runtime::WasmValue::I32(SIMD_SOURCE),
            quench_runtime::WasmValue::I32(SIMD_TARGET),
            quench_runtime::WasmValue::I32(shift),
        ],
    )
    .unwrap();
    let words = read_simd_target(&mut vm, &instance);
    let native = vm
        .programs
        .find_shared(&module.program)
        .and_then(|program| vm.program_state.programs.compiled(program).flatten())
        .and_then(|compiled| compiled.native_entries(0));
    (words, native.is_some_and(|entries| entries > 0))
}

/// Asserts that a vector access past the end of memory traps in compiled code too.
fn assert_simd_access_past_the_end_traps(module: &quench_runtime::WasmModule) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(module).unwrap();
    let error = vm
        .invoke_wasm(
            &instance,
            0,
            &[
                quench_runtime::WasmValue::I32(65_536 - 24),
                quench_runtime::WasmValue::I32(SIMD_TARGET),
                quench_runtime::WasmValue::I32(1),
            ],
        )
        .unwrap_err();
    assert_eq!(
        error.wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );
}

#[test]
fn compiled_wasm_simd_matches_the_interpreter_bit_for_bit() {
    // Vector accesses, the operators compiled code lowers itself (i64x2 add and shift,
    // xor, shuffle, extending multiply) and ones it runs through their kernels (i32x4
    // multiply, popcount, a lane extracted to a scalar), over the same memory in both
    // execution modes.
    let module = lower_with_word_helpers("compiled-simd", simd_combination_operators(), 3);
    // A shift count past the lane width wraps, as Wasm's does.
    for shift in [0, 5, 63, 64, 70] {
        let (interpreted, _) =
            run_simd_module(&module, quench_runtime::ExecutionMode::Interpreted, shift);
        let (compiled, native) =
            run_simd_module(&module, quench_runtime::ExecutionMode::Compiled, shift);
        assert_eq!(compiled, interpreted, "shift {shift}");
        assert!(native, "the SIMD function ran natively");
    }
    assert_simd_access_past_the_end_traps(&module);
}

/// `double(address)`: the two i64 lanes at address, added to themselves, at address + 16.
fn vector_binding_double() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(0),
        },
        Operator::LocalGet { local_index: 0 },
        Operator::V128Load {
            memarg: vector_memarg(0),
        },
        Operator::I64x2Add,
        Operator::V128Store {
            memarg: vector_memarg(16),
        },
        Operator::End,
    ]
}

/// Writes the words of `values` through function 1 and doubles the lanes of the vectors
/// at them, then reads back the words at 16 to 28.
fn double_lanes_and_read_back(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
) -> Vec<Option<quench_runtime::WasmValue>> {
    for (index, value) in [0x7fff_ffff, 1, -1, 3].into_iter().enumerate() {
        vm.invoke_wasm(instance, 1, &i32_values(&[index as i32 * 4, value]))
            .unwrap();
    }
    vm.invoke_wasm(instance, 0, &i32_values(&[0])).unwrap();
    (4..8)
        .map(|index| {
            vm.invoke_wasm(instance, 2, &i32_values(&[index * 4]))
                .unwrap()
        })
        .collect()
}

/// Asserts that the last full source and destination vectors fit, and that partial and
/// wrapped vector accesses trap.
fn assert_vector_boundaries_trap(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    vm.invoke_wasm(instance, 0, &i32_values(&[65_536 - 32]))
        .unwrap();
    for address in [65_536 - 31, 65_536 - 16, -1] {
        assert_eq!(
            vm.invoke_wasm(instance, 0, &i32_values(&[address]))
                .unwrap_err()
                .wasm_trap(),
            Some(quench_runtime::WasmTrap::OutOfBoundsMemory),
            "vector boundary {address}"
        );
    }
}

#[test]
fn compiled_wasm_vector_accesses_compile_through_the_prologue_memory_register() {
    // A function whose only accesses are vector ones binds its memory once, in its
    // prologue, and that binding is its memory register (`memory_register`).
    let module = lower_with_word_helpers("compiled-vector-binding", vector_binding_double(), 1);
    let function = module.residual().function_get(0).expect("double");
    assert_eq!(crate::dispatch_fast::memory_register(function), Some(0));
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let words = double_lanes_and_read_back(&mut vm, &instance);
    // Lane 0 is 0x00000001_7fffffff, lane 1 is 0x00000003_ffffffff; each doubles.
    assert_eq!(
        words,
        i32_values(&[-2, 2, -2, 7])
            .into_iter()
            .map(Some)
            .collect::<Vec<_>>()
    );
    let compiled = vm
        .programs
        .find_shared(&module.program)
        .and_then(|program| vm.program_state.programs.compiled(program).flatten())
        .expect("compiled program");
    assert_eq!(compiled.native_entries(0), Some(1));
    assert_vector_boundaries_trap(&mut vm, &instance);
}
