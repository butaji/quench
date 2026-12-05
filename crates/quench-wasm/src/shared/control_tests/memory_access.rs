//! Wasm control-flow tests: memory access.

use super::*;
use quench_runtime::{ExecutionMode, WasmValue, WasmValue::I32};

/// f64 accumulations through memory (`mem[i] += a * b`, `mem[i] = x -
/// mem[i]`) and an f64 result stored right after it is computed: the
/// results match a direct model in both execution modes.
#[test]
fn f64_memory_updates_match_model_in_both_modes() {
    const UPDATES: &str = r#"(module
      (memory 1)
      (func (export "f") (param $n i32) (result f64)
        (local $i i32) (local $k i32) (local $x f64) (local $sum f64)
        (loop $fill
          (f64.store (i32.shl (local.get $i) (i32.const 3))
            (f64.convert_i32_s (i32.add (local.get $i) (i32.const 1))))
          (f64.store offset=64 (i32.shl (local.get $i) (i32.const 3)) (f64.const 0))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br_if $fill (i32.lt_u (local.get $i) (i32.const 8))))
        (loop $round
          (local.set $i (i32.const 0))
          (loop $cell
            (local.set $x (f64.convert_i32_s (i32.add (local.get $i) (local.get $k))))
            (f64.store (i32.shl (local.get $i) (i32.const 3))
              (f64.add (f64.load (i32.shl (local.get $i) (i32.const 3)))
                (f64.mul (local.get $x) (f64.const 0.5))))
            (f64.store offset=64 (i32.shl (local.get $i) (i32.const 3))
              (f64.sub (local.get $x)
                (f64.load offset=64 (i32.shl (local.get $i) (i32.const 3)))))
            (f64.store offset=128 (i32.shl (local.get $i) (i32.const 3))
              (f64.div (local.get $x) (f64.add (local.get $x) (f64.const 1))))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br_if $cell (i32.lt_u (local.get $i) (i32.const 8))))
          (local.set $k (i32.add (local.get $k) (i32.const 1)))
          (br_if $round (i32.lt_u (local.get $k) (local.get $n))))
        (local.set $i (i32.const 0))
        (loop $total
          (local.set $sum (f64.add (local.get $sum)
            (f64.add (f64.load (i32.shl (local.get $i) (i32.const 3)))
              (f64.add (f64.load offset=64 (i32.shl (local.get $i) (i32.const 3)))
                (f64.load offset=128 (i32.shl (local.get $i) (i32.const 3)))))))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br_if $total (i32.lt_u (local.get $i) (i32.const 8))))
        (local.get $sum)))"#;
    fn model(n: i32) -> f64 {
        let mut a: [f64; 8] = std::array::from_fn(|i| (i + 1) as f64);
        let mut b = [0.0_f64; 8];
        let mut c = [0.0_f64; 8];
        let mut k = 0;
        loop {
            for i in 0..8 {
                let x = f64::from(i as i32 + k);
                a[i] += x * 0.5;
                b[i] = x - b[i];
                c[i] = x / (x + 1.0);
            }
            k += 1;
            if (k as u32) >= (n as u32) {
                break;
            }
        }
        (0..8).fold(0.0, |sum, i| sum + (a[i] + (b[i] + c[i])))
    }
    let engine = crate::Engine::new().compile_wat(UPDATES).unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let module = engine.lower_shared_module_for(mode).unwrap();
        let mut runtime = Runtime::new(TestHost);
        runtime.set_execution_mode(mode);
        let instance = runtime.instantiate_wasm_module(&module).unwrap();
        for n in [1, 2, 7, 100] {
            assert_eq!(
                runtime
                    .invoke_wasm(&instance, 0, &[quench_runtime::WasmValue::I32(n)])
                    .unwrap(),
                Some(quench_runtime::WasmValue::F64(model(n).to_bits())),
                "{mode:?} n={n}"
            );
        }
    }
}

/// Addresses formed by an i32 add wrap modulo 2^32 (a biased index such
/// as `-4 + 8` reaches byte 4), an index whose static offset carries it
/// past 2^32 traps, and so does a wrapped sum past the memory: the same in
/// both execution modes.
#[test]
fn wrapping_addresses_match_wasm_semantics_in_both_modes() {
    const WRAPS: &str = r#"(module
      (memory 1)
      (data (i32.const 0) "\00\01\02\03\04\05\06\07\08\09")
      (func (export "sum") (param $x i32) (param $c i32) (result i32)
        (i32.load8_u (i32.add (local.get $x) (local.get $c))))
      (func (export "biased") (param $x i32) (result i32)
        (i32.load8_u (i32.add (local.get $x) (i32.const 8))))
      (func (export "offset") (param $x i32) (result i32)
        (i32.load8_u offset=4 (local.get $x)))
      (func (export "store") (param $x i32) (result i32)
        (i32.store8 (i32.add (local.get $x) (i32.const 9)) (i32.const 42))
        (i32.load8_u (i32.const 5))))"#;
    let engine = crate::Engine::new().compile_wat(WRAPS).unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let module = engine.lower_shared_module_for(mode).unwrap();
        let mut runtime = Runtime::new(TestHost);
        runtime.set_execution_mode(mode);
        let instance = runtime.instantiate_wasm_module(&module).unwrap();
        let mut call = |index: u32, args: &[quench_runtime::WasmValue]| {
            runtime
                .invoke_wasm(&instance, index, args)
                .map_err(|error| error.wasm_trap())
        };
        assert_eq!(call(0, &[I32(-4), I32(8)]), Ok(Some(I32(4))), "{mode:?}");
        assert_eq!(
            call(0, &[I32(-1), I32(-1)]),
            Err(Some(WasmTrap::OutOfBoundsMemory)),
            "{mode:?}"
        );
        assert_eq!(call(1, &[I32(-4)]), Ok(Some(I32(4))), "{mode:?}");
        assert_eq!(
            call(1, &[I32(-9)]),
            Err(Some(WasmTrap::OutOfBoundsMemory)),
            "{mode:?}"
        );
        assert_eq!(call(2, &[I32(3)]), Ok(Some(I32(7))), "{mode:?}");
        assert_eq!(
            call(2, &[I32(-2)]),
            Err(Some(WasmTrap::OutOfBoundsMemory)),
            "{mode:?}"
        );
        assert_eq!(call(3, &[I32(-4)]), Ok(Some(I32(42))), "{mode:?}");
    }
}

/// A full vector access traps before any partial store or subsequent effect,
/// including when the loaded value is unused. Growth retains the same semantics.
/// The invoke closure the boundary checks drive: `(function index, arguments)` to the result or
/// the trap.
type Call<'a> = dyn FnMut(u32, &[WasmValue]) -> Result<Option<WasmValue>, Option<WasmTrap>> + 'a;

/// A module whose vector load and store sit at `offset`, with memory and table growth.
fn boundary_source(offset: u32) -> String {
    format!(
        r#"(module
          (type $grow_type (func (result i32)))
          (table funcref (elem $grow))
          (memory 1 2)
          (func (export "load") (param i32) (result i32)
            local.get 0 v128.load offset={offset} align=1 i32x4.extract_lane 0)
          (func (export "drop") (param i32) (result i32)
            i32.const 0 i32.const 33 i32.store8
            local.get 0 v128.load offset={offset} align=1 drop
            i32.const 0 i32.const 44 i32.store8 i32.const 7)
          (func (export "store") (param i32)
            local.get 0 v128.const i32x4 0x5a5a5a5a 0x5a5a5a5a 0x5a5a5a5a 0x5a5a5a5a
            v128.store offset={offset} align=1)
          (func (export "byte") (param i32) (result i32) local.get 0 i32.load8_u)
          (func (export "fill") i32.const 65504 i32.const 102 i32.const 32 memory.fill)
          (func $grow (export "grow") (result i32) i32.const 1 memory.grow)
          (func (export "grow_load") (param i32) (result i32)
            i32.const 0 call_indirect (type $grow_type) drop
            local.get 0 v128.load offset={offset} align=1 i32x4.extract_lane 0)
        )"#
    )
}

/// Vector accesses that stay in bounds read back what was stored, and their effects land.
fn check_in_bounds_accesses(offset: u32, mode: ExecutionMode, call: &mut Call<'_>) {
    for address in [0, 1, 15, 31, 65520 - offset] {
        assert_eq!(
            call(2, &[I32(address as i32)]),
            Ok(None),
            "{mode:?} offset={offset}"
        );
        assert_eq!(call(0, &[I32(address as i32)]), Ok(Some(I32(0x5a5a5a5a))));
    }
    assert_eq!(call(1, &[I32(32)]), Ok(Some(I32(7))));
    assert_eq!(call(3, &[I32(0)]), Ok(Some(I32(44))));
}

/// Accesses that straddle the end of memory trap, and the trapping store writes no prefix.
fn check_straddling_accesses(offset: u32, mode: ExecutionMode, call: &mut Call<'_>) {
    for suffix in 0..16 {
        let address = 65536 - suffix;
        assert_eq!(call(4, &[]), Ok(None));
        for index in [0, 1, 2] {
            assert_eq!(
                call(index, &[I32(address)]),
                Err(Some(WasmTrap::OutOfBoundsMemory)),
                "{mode:?} offset={offset} suffix={suffix} function={index}"
            );
        }
        assert_eq!(call(3, &[I32(0)]), Ok(Some(I32(33))));
        for address in 65504..65536 {
            assert_eq!(
                call(3, &[I32(address)]),
                Ok(Some(I32(102))),
                "trapping store changed prefix"
            );
        }
    }
}

/// Negative addresses trap in every vector access.
fn check_negative_addresses(call: &mut Call<'_>) {
    for index in [0, 1, 2] {
        assert_eq!(
            call(index, &[I32(-1)]),
            Err(Some(WasmTrap::OutOfBoundsMemory))
        );
    }
}

/// Memory grown by the table-driven call makes the pages past the old end readable.
fn check_growth(offset: u32, call: &mut Call<'_>) {
    if offset < 65520 {
        assert_eq!(call(6, &[I32(65536)]), Ok(Some(I32(0))));
        assert_eq!(call(2, &[I32(65536)]), Ok(None));
        assert_eq!(call(0, &[I32(65536)]), Ok(Some(I32(0x5a5a5a5a))));
    } else {
        assert_eq!(call(5, &[]), Ok(Some(I32(1))));
        assert_eq!(call(0, &[I32(1)]), Err(Some(WasmTrap::OutOfBoundsMemory)));
    }
}

#[test]
fn vector_memory_boundaries_preserve_traps_effects_and_growth() {
    for offset in [0u32, 1, 17, u32::MAX] {
        let engine = crate::Engine::new()
            .compile_wat(&boundary_source(offset))
            .unwrap();
        for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
            let module = engine.lower_shared_module_for(mode).unwrap();
            let mut runtime = Runtime::new(TestHost);
            runtime.set_execution_mode(mode);
            let instance = runtime.instantiate_wasm_module(&module).unwrap();
            let mut call = |index: u32, args: &[WasmValue]| {
                runtime
                    .invoke_wasm(&instance, index, args)
                    .map_err(|error| error.wasm_trap())
            };
            if offset < 65520 {
                check_in_bounds_accesses(offset, mode, &mut call);
            }
            check_straddling_accesses(offset, mode, &mut call);
            check_negative_addresses(&mut call);
            check_growth(offset, &mut call);
        }
    }
}
