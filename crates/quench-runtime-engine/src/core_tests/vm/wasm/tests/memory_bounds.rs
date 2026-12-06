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

/// The signature of a function taking `params` and returning `results` `i32` values.
fn i32_signature(params: usize, results: usize) -> quench_runtime::WasmSignature {
    quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I32; params],
        results: vec![quench_runtime::WasmType::I32; results],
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

/// Asserts that entry `index` of `instance` traps with an out-of-bounds memory access for `args`.
fn assert_out_of_bounds(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    index: u32,
    args: &[quench_runtime::WasmValue],
) {
    assert_eq!(
        vm.invoke_wasm(instance, index, args)
            .unwrap_err()
            .wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );
}

/// Entry 0 copies `(destination, source, length)` and reads the word at 0;
/// entry 1 stores `(address, value)` as a word.
fn memory_copy_module() -> quench_runtime::WasmModule {
    one_page_module(
        "compiled-memory-copy",
        [
            embedded_body(
                i32_signature(3, 1),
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
                i32_signature(2, 0),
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

/// Invokes entry 0 of the copy module with the `i32` arguments `args`.
fn invoke_copy(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    args: &[i32],
) -> Result<Option<quench_runtime::WasmValue>, quench_runtime::JsError> {
    let values = args
        .iter()
        .map(|value| quench_runtime::WasmValue::I32(*value))
        .collect::<Vec<_>>();
    vm.invoke_wasm(instance, 0, &values)
}

/// Asserts that overlapping copies move bytes as if the source were read first.
fn assert_overlapping_copies_move_bytes(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    vm.invoke_wasm(
        instance,
        1,
        &[
            quench_runtime::WasmValue::I32(0),
            quench_runtime::WasmValue::I32(0x0403_0201),
        ],
    )
    .unwrap();
    // Forward overlap: bytes 0..3 move up by one.
    assert_eq!(
        invoke_copy(vm, instance, &[1, 0, 3]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x0302_0101))
    );
    // Backward overlap: bytes 1..4 move down by one.
    assert_eq!(
        invoke_copy(vm, instance, &[0, 1, 3]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x0303_0201))
    );
    assert_eq!(
        invoke_copy(vm, instance, &[0, 0, 0]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x0303_0201))
    );
}

/// Asserts that copies past the end of memory trap, and that an empty copy at the end does not.
fn assert_copy_bounds(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    const PAGE: i32 = 65_536;
    // A range past the end traps before any byte moves, from either side.
    for args in [[PAGE - 2, 0, 4], [0, PAGE - 2, 4]] {
        let error = invoke_copy(vm, instance, &args).unwrap_err();
        assert_eq!(
            error.wasm_trap(),
            Some(quench_runtime::WasmTrap::OutOfBoundsMemory),
            "{args:?}"
        );
    }
    // An empty copy at the end is in bounds; one byte further is not.
    assert!(invoke_copy(vm, instance, &[PAGE, PAGE, 0]).is_ok());
    assert!(invoke_copy(vm, instance, &[PAGE + 1, 0, 0]).is_err());
}

/// Asserts that `memory.copy` moves overlapping ranges and traps out of bounds.
#[test]
fn compiled_wasm_memory_copy_moves_overlapping_ranges_and_traps_out_of_bounds() {
    let module = memory_copy_module();
    let (mut vm, instance) = compiled_instance(&module);
    assert_overlapping_copies_move_bytes(&mut vm, &instance);
    assert_copy_bounds(&mut vm, &instance);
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

/// Entry 0 fills `length` bytes at `address` with `value` by `memory.fill`, then reads the word at 0;
/// entry 1 returns `memory.size`.
fn memory_size_and_fill_module() -> quench_runtime::WasmModule {
    one_page_module(
        "compiled-memory-size-fill",
        [
            embedded_body(
                i32_signature(3, 1),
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
                i32_signature(0, 1),
                vec![Operator::MemorySize { mem: 0 }, Operator::End],
            ),
        ],
    )
}

/// Asserts that a fill inside the page reads back and `memory.size` reports one page.
fn assert_fill_and_size_results(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    assert_eq!(
        vm.invoke_wasm(
            instance,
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
        vm.invoke_wasm(instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(1))
    );
}

/// Asserts that `memory.fill` and `memory.size` keep the one-page bounds and their results.
#[test]
fn compiled_wasm_memory_size_and_fill_preserve_bounds_and_results() {
    let module = memory_size_and_fill_module();
    let (mut vm, instance) = compiled_instance(&module);
    assert_fill_and_size_results(&mut vm, &instance);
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
    assert_out_of_bounds(
        &mut vm,
        &instance,
        0,
        &[
            quench_runtime::WasmValue::I32(65_535),
            quench_runtime::WasmValue::I32(0xff),
            quench_runtime::WasmValue::I32(2),
        ],
    );
}

/// Entry 0 loads the word at `(base, index)`, the wrapped sum of its arguments.
fn wrapped_load_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Add,
        Operator::I32Load {
            memarg: word_memarg(0),
        },
        Operator::End,
    ]
}

/// Entry 1 stores a word at the wrapped sum of its first two arguments, with the third as value.
fn wrapped_store_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Add,
        Operator::LocalGet { local_index: 2 },
        Operator::I32Store {
            memarg: word_memarg(0),
        },
        Operator::End,
    ]
}

/// Entry 2 loads the word at its argument plus the memarg offset `0x20`.
fn offset_load_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::I32Load {
            memarg: word_memarg(0x20),
        },
        Operator::End,
    ]
}

fn wrapping_addresses_module() -> quench_runtime::WasmModule {
    one_page_module(
        "compiled-wasm-wrapping-addresses",
        [
            embedded_body(i32_signature(2, 1), wrapped_load_operators()),
            embedded_body(i32_signature(3, 0), wrapped_store_operators()),
            embedded_body(i32_signature(1, 1), offset_load_operators()),
        ],
    )
}

/// Asserts that writes through a wrapped i32 address and through its low form read back through each other.
fn assert_wrapped_stores_alias_low_addresses(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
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
    // A write to the low address reads back through the wrapped form.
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
}

/// Asserts that a write through the wrapped address reads back through the low address.
fn assert_wrapped_stores_read_low_addresses(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    let base = quench_runtime::WasmValue::I32(-16);
    let index = quench_runtime::WasmValue::I32(0x30);
    let stored = quench_runtime::WasmValue::I32(0x1234_5678);
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[base, index, stored]).unwrap(),
        None
    );
    assert_eq!(
        vm.invoke_wasm(
            instance,
            0,
            &[
                quench_runtime::WasmValue::I32(0x20),
                quench_runtime::WasmValue::I32(0)
            ],
        )
        .unwrap(),
        Some(quench_runtime::WasmValue::I32(0x1234_5678))
    );
}

/// Asserts that addresses which wrap past the one-page memory trap, as a four-byte access.
fn assert_wrapped_addresses_trap(vm: &mut Vm, instance: &quench_runtime::WasmInstance) {
    // An i32 address of 0xffff_ffff still points outside this one-page
    // memory for a four-byte load.
    assert_out_of_bounds(
        vm,
        instance,
        0,
        &[
            quench_runtime::WasmValue::I32(-16),
            quench_runtime::WasmValue::I32(0x0f),
        ],
    );
    // A carried i32 addition can wrap to the first byte past the
    // one-page memory; modulo arithmetic must not make it accessible.
    assert_out_of_bounds(
        vm,
        instance,
        0,
        &[
            quench_runtime::WasmValue::I32(-16),
            quench_runtime::WasmValue::I32(0x1_0010),
        ],
    );
    // A carried address wrapping to len - 1 still traps for the full
    // four-byte access, even though its first byte is in bounds.
    assert_out_of_bounds(
        vm,
        instance,
        0,
        &[
            quench_runtime::WasmValue::I32(-16),
            quench_runtime::WasmValue::I32(0x1_000f),
        ],
    );
}

/// Asserts that wrapping i32 addresses keep the load, store and trap behaviour of the memory.
#[test]
fn compiled_wasm_wrapping_addresses_preserve_load_store_and_traps() {
    let module = wrapping_addresses_module();
    let (mut vm, instance) = compiled_instance(&module);
    assert_wrapped_stores_alias_low_addresses(&mut vm, &instance);
    assert_wrapped_stores_read_low_addresses(&mut vm, &instance);
    assert_wrapped_addresses_trap(&mut vm, &instance);
    // A memarg offset is added without i32 wrapping; carrying it through
    // 2^32 must trap even though the memory reservation repeats there.
    assert_out_of_bounds(
        &mut vm,
        &instance,
        2,
        &[quench_runtime::WasmValue::I32(-16)],
    );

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
