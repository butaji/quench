//! OSR number conversion tests: wrapping and bounds.

use super::*;
use crate::core_tests::vm::tests::function_named;

// The index of the function named `name` in `program`.
/// The program source of `shared_osr_bounded_entries_prove_products_and_widen_beyond_their_bound`.
const SHARED_OSR_BOUNDED_ENTRIES_PROVE_PRODUCTS_AND_WIDEN_BEYOND_THEIR_BOUND_SOURCE: &str = r#"
(function () {
function mix(x, a, n) {
  var xh = x >> 4, s = 0;
  for (var i = 0; i < n; i++) { var l = a[i] & 0x3fff; s = s + xh * l; }
  return s;
}
var a = []; for (var k = 0; k < 64; k++) a.push((k * 2654435761) & 0xfffffff);
var t = 0;
for (var q = 0; q < 3000; q++) t = (t + mix(q & 0xfff, a, 64)) % 1000000007;
var big = mix(0x7fffffff, a, 64);
print(t + " " + big + " " + (big > 2147483647));
})();
"#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_bounded_entries_prove_products_and_widen_beyond_their_bound() {
    // `xh` is an `i32` the loop never writes, a factor of products with 14-bit values: a
    // bound checked at entry proves them exact. A later call's `xh` beyond that bound must
    // still give the exact (non-`i32`) products, through the widened recompilation.
    let source = SHARED_OSR_BOUNDED_ENTRIES_PROVE_PRODUCTS_AND_WIDEN_BEYOND_THEIR_BOUND_SOURCE;
    let program = Engine::specialize(source, "osr-bounded-entries.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
    assert!(
        interpreted_output.borrow()[0].ends_with(" true"),
        "{:?}",
        interpreted_output.borrow()
    );
}

/// The program source of `shared_osr_widens_an_int32_field_that_holds_a_double`.
const SHARED_OSR_WIDENS_AN_INT32_FIELD_THAT_HOLDS_A_DOUBLE_SOURCE: &str = r#"
      function sum(o, a) {
        var s = 0;
        for (var i = 0; i < o.n; i++) s += a[i] * o.k;
        return s;
      }
      var a = [], o = { n: 500, k: 3 }, t = 0;
      for (var i = 0; i < 500; i++) a.push(i);
      for (var c = 0; c < 400; c++) { if (c == 200) o.k = 0.5; t += sum(o, a); }
      print(t);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_widens_an_int32_field_that_holds_a_double() {
    // `o.k` holds an `i32` while the loop compiles; once it holds 0.5 the entry declines,
    // naming the field, and the next compilation holds it as an `f64`.
    let source = SHARED_OSR_WIDENS_AN_INT32_FIELD_THAT_HOLDS_A_DOUBLE_SOURCE;
    let program = Engine::specialize(source, "osr-field-widening.js").unwrap();
    let function_id = function_named(&program, "sum");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["87325000"]);
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        if !crate::compiled::loop_tier_compiles(policy) {
            continue;
        }
        assert_sum_loop_ran_natively(&compiled, function_id, policy);
    }
}

/// Requires that the hot `sum` loop ran natively under `policy` with no exits.
fn assert_sum_loop_ran_natively(
    compiled: &Vm,
    function_id: usize,
    policy: quench_runtime::MemoryPolicy,
) {
    let views = compiled
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .expect("main program lane views");
    let osr = views
        .get(function_id)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("hot sum loop lane view")
        .osr_diagnostics(&compiled.specializations().borrow());
    // The lane path reads the field dynamically, so a double needs no entry widening;
    // the verified lowering instead recompiled with the field held as an f64.
    assert!(
        osr.native_region_runs > 0,
        "the double field left native code under {policy:?}: {osr:?}"
    );
    assert_eq!(osr.exits, 0, "{policy:?}: {osr:?}");
}

/// The program source of `shared_osr_wrapping_left_shift_preserves_negative_zero_products`.
const SHARED_OSR_WRAPPING_LEFT_SHIFT_PRESERVES_NEGATIVE_ZERO_PRODUCTS_SOURCE: &str = r#"
function shiftedZero(a, n) {
  var negatives = 0;
  for (var i = 0; i < n; i++) {
    var shifted = (a[i] & 0x7fffffff) << 1;
    var product = shifted * 0;
    if (1 / product < 0) negatives++;
  }
  return negatives;
}
var a = [];
for (var i = 0; i < 400; i++) a.push(i % 2 ? 0x40000000 : 1);
var result = 0;
for (var j = 0; j < 100; j++) result = shiftedZero(a, 400);
print(result);
"#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_wrapping_left_shift_preserves_negative_zero_products() {
    let source = SHARED_OSR_WRAPPING_LEFT_SHIFT_PRESERVES_NEGATIVE_ZERO_PRODUCTS_SOURCE;
    let program = Engine::specialize(source, "osr-wrapping-shift-zero.js").unwrap();
    let function_id = function_named(&program, "shiftedZero");
    for policy in quench_runtime::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_memory_policy(policy);
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["200"], "{policy:?}");
        if crate::compiled::loop_tier_compiles(policy) {
            let views = vm
                .programs
                .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
                .unwrap();
            let diagnostics =
                quench_runtime::vm::program_store::derived_lane_view(&views[function_id])
                    .unwrap()
                    .osr_diagnostics(&vm.specializations().borrow());
            assert!(
                diagnostics.native_region_runs > 0,
                "{policy:?}: {diagnostics:?}"
            );
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_wraps_sums_only_int32_conversions_read() {
    // `u` leaves the `i32`s but is read only by `|` and `>>`, which see it modulo 2^32;
    // `v`, the same sum, is compared, so it must hold the exact Number.
    let source = r#"
function wrap(a, n) {
  var s = 0, t = 0;
  for (var i = 0; i < n; i++) {
    var u = a[i] + 0x7ffffff0;
    s = (s + (u | 0) + (u >> 3)) | 0;
    var v = a[i] + 0x7ffffff0;
    if (v > 0x7fffffff) t++;
  }
  return s + " " + t;
}
var a = [];
for (var i = 0; i < 400; i++) a.push((i * 7) % 40);
var out = "";
for (var c = 0; c < 300; c++) out = wrap(a, 400);
print(out);
"#;
    let program = Engine::specialize(source, "osr-truncated-sums.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_bounds_an_index_sum_with_its_read() {
    // `j + k` feeds the element read right after it: one check below the length proves the
    // sum an `i32` too. A `k` that takes the sum past the `i32`s reads `undefined`, as the
    // general path does.
    let source = r#"
function gather(a, k, n) {
  var s = 0, misses = 0;
  for (var i = 0; i < n; i++) {
    var j = (i * 7) % n;
    var v = a[j + k];
    if (v === undefined) misses++; else s += v;
  }
  return s + ":" + misses;
}
var a = [];
for (var i = 0; i < 300; i++) a.push(i * 3 + 1);
var out = [];
for (var c = 0; c < 300; c++) out.push(gather(a, c % 50 == 49 ? 2147483600 : c % 3, 290));
print(out.slice(45, 52).join(" "));
"#;
    let program = Engine::specialize(source, "osr-index-sum.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
}
