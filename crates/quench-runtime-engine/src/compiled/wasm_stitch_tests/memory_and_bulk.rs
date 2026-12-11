//! Stitched wasm tests: memory and bulk.

use super::*;

#[test]
fn stitched_loads_and_stores_check_and_move_as_the_interpreter() {
    let module = memory_module();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let mut memory = vec![0u8; 1 << 16];
    let (_store_code, store) = stitched(&vm, &module, 0);
    for (address, value) in [
        (0_i32, 0x1234_8765_i64),
        (100, -2),
        (65520, 0x7fff),
        (65521, 1),
        (-1, 5),
    ] {
        let words = [u64::from(address as u32), value as u64];
        let expected = interpreted(
            &mut vm,
            &instance,
            0,
            &[WasmValue::I32(address), WasmValue::I64(value)],
        );
        assert_eq!(
            run_over(store, &mut memory, &words),
            expected,
            "store/load at {address}"
        );
    }
    let (_byte_code, byte) = stitched(&vm, &module, 1);
    for address in [8_i32, 9, 65535, 65536, -8] {
        let expected = interpreted(&mut vm, &instance, 1, &[WasmValue::I32(address)]);
        assert_eq!(
            run_over(byte, &mut memory, &[u64::from(address as u32)]),
            expected,
            "byte at {address}"
        );
    }
}

#[test]
fn stitched_float_select_and_unreachable_rows_agree_with_the_interpreter() {
    let module = float_module();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let (_code, f64s) = stitched(&vm, &module, 0);
    for (a, b) in [
        (1.5_f64, 2.0_f64),
        (-3.25, 0.5),
        (f64::NAN, 1.0),
        (1e300, 1e10),
        (0.0, -0.0),
    ] {
        let expected = interpreted(
            &mut vm,
            &instance,
            0,
            &[WasmValue::F64(a.to_bits()), WasmValue::F64(b.to_bits())],
        );
        assert_eq!(
            run(f64s, &[a.to_bits(), b.to_bits()]),
            expected,
            "f64 {a} {b}"
        );
    }
    let (_code, f32s) = stitched(&vm, &module, 1);
    assert_f32_rows(&mut vm, &instance, f32s);
    let (_code, trap) = stitched(&vm, &module, 2);
    for a in [0_i32, 5] {
        assert_eq!(
            run(trap, &[u64::from(a as u32)]),
            interpreted(&mut vm, &instance, 2, &[WasmValue::I32(a)]),
            "trap {a}"
        );
    }
}

fn assert_f32_rows(
    mut vm: &mut quench_runtime::vm::Vm,
    instance: &quench_runtime::WasmInstance,
    f32s: Entry,
) {
    for (a, b) in [(4.0_f32, 1.0_f32), (2.0, -0.5), (-1.0, 0.0)] {
        let words = [u64::from(a.to_bits()), u64::from(b.to_bits())];
        let expected = interpreted(
            &mut vm,
            &instance,
            1,
            &[WasmValue::F32(a.to_bits()), WasmValue::F32(b.to_bits())],
        );
        assert_eq!(run(f32s, &words), expected, "f32 {a} {b}");
    }
}

#[test]
fn stitched_bulk_memory_rows_fill_copy_and_trap_as_the_interpreter() {
    let module = bulk_module();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    // The interpreter runs over the instance's memory; the rows over this mirror, kept equal by
    // running the same calls in the same order.
    let mut memory = vec![0u8; 1 << 16];
    let (_fill_code, fill) = stitched(&vm, &module, 0);
    let (_copy_code, copy) = stitched(&vm, &module, 1);
    let calls: [(usize, [i32; 3]); 9] = [
        (0, [10, 0xab, 20]),
        (0, [65530, 7, 6]),
        (0, [65530, 7, 7]),
        (0, [0, 1, 0]),
        (1, [100, 10, 20]),
        (1, [15, 10, 20]),
        (1, [5, 10, 20]),
        (1, [65535, 0, 2]),
        (1, [0, 65535, 2]),
    ];
    for (function, [a, b, c]) in calls {
        let entry = if function == 0 { fill } else { copy };
        let words = [
            u64::from(a as u32),
            u64::from(b as u32),
            u64::from(c as u32),
        ];
        let arguments = [WasmValue::I32(a), WasmValue::I32(b), WasmValue::I32(c)];
        let expected = interpreted(&mut vm, &instance, function as u32, &arguments);
        assert_eq!(
            run_over(entry, &mut memory, &words),
            expected,
            "function {function} ({a}, {b}, {c})"
        );
    }
}
