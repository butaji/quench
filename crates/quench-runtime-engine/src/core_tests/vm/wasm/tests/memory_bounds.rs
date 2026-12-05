//! Wasm runtime tests: memory bounds.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

/// A four-byte access at `offset` with natural alignment in memory 0.
fn word_memarg(offset: u64) -> wasmparser::MemArg {
    wasmparser::MemArg {
        align: 2,
        max_align: 2,
        offset,
        memory: 0,
    }
}

/// The single page of memory, which cannot grow, that every module here declares.
fn one_page_memory() -> quench_runtime::WasmMemory {
    quench_runtime::WasmMemory {
        ty: wasmparser::MemoryType {
            initial: 1,
            maximum: Some(1),
            memory64: false,
            shared: false,
            page_size_log2: None,
        },
        import: None,
    }
}

/// Lowers `bodies` into a module whose only memory is `one_page_memory`.
fn one_page_module<I>(
    name: &str,
    bodies: impl IntoIterator<Item = quench_runtime::WasmFunctionBody<I>>,
) -> quench_runtime::WasmModule
where
    I: IntoIterator<Item = Result<Operator<'static>, wasmparser::BinaryReaderError>> + Clone,
{
    quench_runtime::Engine::lower_wasm_module_with_state(
        name,
        bodies,
        &quench_runtime::WasmTypes::default(),
        &[],
        &[one_page_memory()],
        &[],
    )
    .unwrap()
}

/// Entry 0 copies `(destination, source, length)` and reads the word at 0;
/// entry 1 stores a word at `(address, value)`.
fn memory_copy_module() -> quench_runtime::WasmModule {
    one_page_module(
        "compiled-memory-copy",
        [
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![quench_runtime::WasmType::I32; 3],
                    results: vec![quench_runtime::WasmType::I32],
                },
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::LocalGet { local_index: 2 },
                    Operator::MemoryCopy {
                        dst_mem: 0,
                        src_mem: 0,
                    },
                    Operator::I32Const { value: 0 },
                    Operator::I32Load {
                        memarg: word_memarg(0),
                    },
                    Operator::End,
                ],
            ),
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![quench_runtime::WasmType::I32; 2],
                    results: vec![],
                },
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::I32Store {
                        memarg: word_memarg(0),
                    },
                    Operator::End,
                ],
            ),
        ],
    )
}

/// Asserts that `memory.copy` moves overlapping ranges and traps before moving any byte out of bounds.
#[test]
fn compiled_wasm_memory_copy_moves_overlapping_ranges_and_traps_out_of_bounds() {
    const PAGE: i32 = 65_536;
    let module = memory_copy_module();
    let (mut vm, instance) = compiled_instance(&module);
    let i32s = |values: &[i32]| {
        values
            .iter()
            .map(|value| quench_runtime::WasmValue::I32(*value))
            .collect::<Vec<_>>()
    };
    let copy = |vm: &mut Vm, args: &[i32]| vm.invoke_wasm(&instance, 0, &i32s(args));
    vm.invoke_wasm(&instance, 1, &i32s(&[0, 0x0403_0201]))
        .unwrap();
    // Forward overlap: bytes 0..3 move up by one.
    assert_eq!(
        copy(&mut vm, &[1, 0, 3]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x0302_0101))
    );
    // Backward overlap: bytes 1..4 move down by one.
    assert_eq!(
        copy(&mut vm, &[0, 1, 3]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x0303_0201))
    );
    // A range past the end traps before any byte moves, from either side.
    for args in [[PAGE - 2, 0, 4], [0, PAGE - 2, 4]] {
        let error = copy(&mut vm, &args).unwrap_err();
        assert_eq!(
            error.wasm_trap(),
            Some(quench_runtime::WasmTrap::OutOfBoundsMemory),
            "{args:?}"
        );
    }
    assert_eq!(
        copy(&mut vm, &[0, 0, 0]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x0303_0201))
    );
    // An empty copy at the end is in bounds; one byte further is not.
    assert!(copy(&mut vm, &[PAGE, PAGE, 0]).is_ok());
    assert!(copy(&mut vm, &[PAGE + 1, 0, 0]).is_err());
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("memory.copy compiled");
    assert!(
        compiled
            .native_entries(0)
            .is_some_and(|entries| entries > 0)
    );
}

/// Entry 0 stores `value` over `length` bytes at `address` with `memory.fill`, then reads the word at 0;
/// entry 1 returns `memory.size`.
fn memory_size_and_fill_module() -> quench_runtime::WasmModule {
    one_page_module(
        "compiled-memory-size-fill",
        [
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![
                        quench_runtime::WasmType::I32,
                        quench_runtime::WasmType::I32,
                        quench_runtime::WasmType::I32,
                    ],
                    results: vec![quench_runtime::WasmType::I32],
                },
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::LocalGet { local_index: 2 },
                    Operator::MemoryFill { mem: 0 },
                    Operator::I32Const { value: 0 },
                    Operator::I32Load {
                        memarg: word_memarg(0),
                    },
                    Operator::End,
                ],
            ),
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![quench_runtime::WasmType::I32],
                },
                vec![Operator::MemorySize { mem: 0 }, Operator::End],
            ),
        ],
    )
}

/// Asserts that `memory.fill` and `memory.size` keep the one-page bounds and their results.
#[test]
fn compiled_wasm_memory_size_and_fill_preserve_bounds_and_results() {
    let module = memory_size_and_fill_module();
    let (mut vm, instance) = compiled_instance(&module);
    assert_eq!(
        vm.invoke_wasm(
            &instance,
            0,
            &[
                quench_runtime::WasmValue::I32(0),
                quench_runtime::WasmValue::I32(0x2a),
                quench_runtime::WasmValue::I32(4),
            ],
        )
        .unwrap(),
        Some(quench_runtime::WasmValue::I32(0x2a2a_2a2a))
    );
    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(1))
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("memory operations compiled");
    assert_eq!(compiled.native_entries(0), Some(1));
    assert_eq!(compiled.native_entries(1), Some(1));
    assert_eq!(
        vm.invoke_wasm(
            &instance,
            0,
            &[
                quench_runtime::WasmValue::I32(65_535),
                quench_runtime::WasmValue::I32(0xff),
                quench_runtime::WasmValue::I32(2),
            ],
        )
        .unwrap_err()
        .wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );
}

/// Entry 0 loads a word at `(base, index)`; entry 1 stores `(base, index, value)`;
/// entry 2 loads a word at its argument plus offset `0x20`.
fn wrapping_addresses_module() -> quench_runtime::WasmModule {
    one_page_module(
        "compiled-wasm-wrapping-addresses",
        [
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![quench_runtime::WasmType::I32, quench_runtime::WasmType::I32],
                    results: vec![quench_runtime::WasmType::I32],
                },
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::I32Add,
                    Operator::I32Load {
                        memarg: word_memarg(0),
                    },
                    Operator::End,
                ],
            ),
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![
                        quench_runtime::WasmType::I32,
                        quench_runtime::WasmType::I32,
                        quench_runtime::WasmType::I32,
                    ],
                    results: vec![],
                },
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::I32Add,
                    Operator::LocalGet { local_index: 2 },
                    Operator::I32Store {
                        memarg: word_memarg(0),
                    },
                    Operator::End,
                ],
            ),
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![quench_runtime::WasmType::I32],
                    results: vec![quench_runtime::WasmType::I32],
                },
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::I32Load {
                        memarg: word_memarg(0x20),
                    },
                    Operator::End,
                ],
            ),
        ],
    )
}

/// Asserts that a wrapped i32 address and its low form name the same word, in both directions.
fn assert_wrapped_addresses_alias(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    let base = quench_runtime::WasmValue::I32(-16);
    let index = quench_runtime::WasmValue::I32(0x30);
    let stored = quench_runtime::WasmValue::I32(0x1234_5678);

    // The i32 addition wraps to 0x20, so both operations name the same
    // low address instead of trapping at the 4 GiB boundary.
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[base, index, stored]).unwrap(),
        None
    );
    assert_eq!(
        vm.invoke_wasm(instance, 0, &[base, index]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x1234_5678))
    );
    // Writes through the wrapped form of an address read back through its low form,
    // and the other way round.
    assert_eq!(
        vm.invoke_wasm(
            instance,
            1,
            &[
                quench_runtime::WasmValue::I32(0x20),
                quench_runtime::WasmValue::I32(0),
                quench_runtime::WasmValue::I32(0x2468_1357),
            ],
        )
        .unwrap(),
        None
    );
    assert_eq!(
        vm.invoke_wasm(instance, 0, &[base, index]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x2468_1357))
    );
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[base, index, stored]).unwrap(),
        None
    );
    assert_eq!(
        vm.invoke_wasm(
            instance,
            0,
            &[quench_runtime::WasmValue::I32(0x20), quench_runtime::WasmValue::I32(0)],
        )
        .unwrap(),
        Some(quench_runtime::WasmValue::I32(0x1234_5678))
    );
}

/// Asserts that addresses which wrap past the one-page memory trap, as a four-byte access.
fn assert_wrapped_addresses_trap(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    // An i32 address of 0xffff_ffff still points outside this one-page
    // memory for a four-byte load.
    assert_eq!(
        vm.invoke_wasm(
            instance,
            0,
            &[quench_runtime::WasmValue::I32(-16), quench_runtime::WasmValue::I32(0x0f),],
        )
        .unwrap_err()
        .wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );

    // A carried i32 addition can wrap to the first byte past the
    // one-page memory; modulo arithmetic must not make it accessible.
    assert_eq!(
        vm.invoke_wasm(
            instance,
            0,
            &[quench_runtime::WasmValue::I32(-16), quench_runtime::WasmValue::I32(0x1_0010),],
        )
        .unwrap_err()
        .wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );

    // A carried address wrapping to len - 1 still traps for the full
    // four-byte access, even though its first byte is in bounds.
    assert_eq!(
        vm.invoke_wasm(
            instance,
            0,
            &[quench_runtime::WasmValue::I32(-16), quench_runtime::WasmValue::I32(0x1_000f),],
        )
        .unwrap_err()
        .wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );
}

/// Asserts that a memarg offset carried through 2^32 traps, though the memory reservation repeats there.
fn assert_memarg_offset_carry_traps(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    // A memarg offset is added without i32 wrapping; carrying it through
    // 2^32 must trap even though the memory reservation repeats there.
    assert_eq!(
        vm.invoke_wasm(instance, 2, &[quench_runtime::WasmValue::I32(-16)])
            .unwrap_err()
            .wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );
}

/// Asserts that wrapping i32 addresses keep the load, store and trap behaviour of the memory.
#[test]
fn compiled_wasm_wrapping_addresses_preserve_load_store_and_traps() {
    let module = wrapping_addresses_module();
    let (mut vm, instance) = compiled_instance(&module);
    assert_wrapped_addresses_alias(&mut vm, &instance);
    assert_wrapped_addresses_trap(&mut vm, &instance);
    assert_memarg_offset_carry_traps(&mut vm, &instance);

    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("wrapping memory accessors compiled");
    assert!(compiled.native_entries(0).unwrap_or_default() >= 4);
    assert!(compiled.native_entries(1).unwrap_or_default() >= 1);
    assert_eq!(compiled.native_entries(2), Some(1));
}
