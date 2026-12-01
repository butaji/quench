//! VM regressions: osr number conversions.

use super::*;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_remainder_preserves_number_edges_and_coercion() {
    let source = r#"
      function remainderLoop(left, right) {
        let result = 0;
        for (let i = 0; i < 64; i++) result = left % right;
        return result;
      }
      for (let i = 0; i < 100; i++) remainderLoop(7, 3);
      const pairs = [[-4, 2], [-0, 3], [4, -2], [1, 0], [1, -0],
        [Infinity, 2], [-Infinity, 2], [2, Infinity], [-2, -Infinity],
        [NaN, 2], [2, NaN], [-2147483648, -1], [0.5, 0.2], [5.5, 2]];
      const results = [];
      for (const pair of pairs) {
        const value = remainderLoop(pair[0], pair[1]);
        results.push(Object.is(value, -0) ? '-0' : String(value));
      }
      print(results.join(','));
      let calls = 0;
      print(remainderLoop({valueOf() {calls++; return 7;}}, 3));
      print(calls);
    "#;
    let program = Engine::specialize(source, "osr-remainder-number-edges.js").unwrap();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "remainderLoop")
        })
        .unwrap();
    for compiled in [false, true] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if compiled {
            vm.set_execution_mode(crate::ExecutionMode::Compiled);
            vm.programs.enable_js_jit_diagnostics();
        }
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [
                "-0,-0,0,NaN,NaN,NaN,NaN,2,-2,NaN,NaN,-0,0.09999999999999998,1.5",
                "1",
                "64",
            ]
        );
        if compiled {
            let views = vm
                .programs
                .views_in_lane(super::super::program_store::ProgramId::MAIN)
                .unwrap();
            let diagnostics = views
                .get(function_id)
                .and_then(super::super::program_store::derived_lane_view)
                .unwrap()
                .osr_diagnostics();
            assert!(
                diagnostics.native_region_runs > 0,
                "remainder must run natively: {diagnostics:?}"
            );
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_number_comparison_results_are_booleans() {
    let source = r#"
      function compareLoop(left, right) {
        let answer = false;
        let count = 0;
        for (let i = 0; i < 2000; i++) {
          answer = left === right || left < right;
          if (answer) count++;
        }
        return [answer, count];
      }
      print(JSON.stringify(compareLoop(1, 2)));
      print(JSON.stringify(compareLoop(0, -0)));
      print(JSON.stringify(compareLoop(NaN, NaN)));
      print(JSON.stringify(compareLoop(Infinity, 2)));
      let calls = 0;
      print(JSON.stringify(compareLoop({valueOf() {calls++; return 1;}}, 2)));
      print(calls);
      const thrown = {};
      let throws = 0;
      let same = false;
      try { compareLoop({valueOf() {throws++; throw thrown;}}, 2); }
      catch (error) {same = error === thrown;}
      print(throws);
      print(same);
    "#;
    let program = Engine::specialize(source, "osr-number-comparison-results.js").unwrap();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "compareLoop")
        })
        .unwrap();
    for compiled in [false, true] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if compiled {
            vm.set_execution_mode(crate::ExecutionMode::Compiled);
            vm.programs.enable_js_jit_diagnostics();
        }
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [
                "[true,2000]",
                "[true,2000]",
                "[false,0]",
                "[false,0]",
                "[true,2000]",
                "2000",
                "1",
                "true",
            ]
        );
        if compiled {
            let views = vm
                .programs
                .views_in_lane(super::super::program_store::ProgramId::MAIN)
                .unwrap();
            let diagnostics = views
                .get(function_id)
                .and_then(super::super::program_store::derived_lane_view)
                .unwrap()
                .osr_diagnostics();
            assert!(
                diagnostics.native_region_runs > 0,
                "comparison results must run natively: {diagnostics:?}"
            );
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_bounded_entries_prove_products_and_widen_beyond_their_bound() {
    // `xh` is an `i32` the loop never writes, a factor of products with 14-bit values: a
    // bound checked at entry proves them exact. A later call's `xh` beyond that bound must
    // still give the exact (non-`i32`) products, through the widened recompilation.
    let source = r#"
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
    let program = Engine::specialize(source, "osr-bounded-entries.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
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

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_widens_an_int32_field_that_holds_a_double() {
    // `o.k` holds an `i32` while the loop compiles; once it holds 0.5 the entry declines,
    // naming the field, and the next compilation holds it as an `f64`.
    let source = r#"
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
    let program = Engine::specialize(source, "osr-field-widening.js").unwrap();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "sum")
        })
        .unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["87325000"]);
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let views = compiled
            .programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .expect("main program lane views");
        let osr = views
            .get(function_id)
            .and_then(super::super::program_store::derived_lane_view)
            .expect("hot sum loop lane view")
            .osr_diagnostics();
        // The lane path reads the field dynamically, so a double needs no entry widening;
        // the verified lowering instead recompiled with the field held as an f64.
        assert!(
            osr.native_region_runs > 0,
            "the double field left native code under {policy:?}: {osr:?}"
        );
        assert_eq!(osr.exits, 0, "{policy:?}: {osr:?}");
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_wrapping_left_shift_preserves_negative_zero_products() {
    let source = r#"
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
    let program = Engine::specialize(source, "osr-wrapping-shift-zero.js").unwrap();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "shiftedZero")
        })
        .unwrap();
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_memory_policy(policy);
        vm.set_execution_mode(crate::ExecutionMode::Compiled);
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["200"], "{policy:?}");
        if super::super::compiled::loop_tier_compiles(policy) {
            let views = vm
                .programs
                .views_in_lane(super::super::program_store::ProgramId::MAIN)
                .unwrap();
            let diagnostics = super::super::program_store::derived_lane_view(&views[function_id])
                .unwrap()
                .osr_diagnostics();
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
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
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
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
}

/// Runs `program` in a compiled-mode VM with JS entry specializations disabled, capturing its output.
fn execute_compiled_script(program: &crate::ResidualProgram) -> (Vm, Rc<RefCell<Vec<String>>>) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.programs.disable_js_entry_specializations();
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.execute(program).unwrap();
    (vm, output)
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_numeric_relations_keep_signed_int32_ordering() {
    crate::vm::tier_policy::force_admission();
    let program = Engine::compile(crate::ExecutionRequest::script(
        r#"
          function countNegative() {
            let index = -40;
            let count = 0;
            while (index < 0) {
              count++;
              index++;
            }
            return count;
          }
          let result = 0;
          for (let call = 0; call < 100; call++) result += countNegative();
          print(result);
        "#,
        "osr-signed-int32-relation.js",
    ))
    .unwrap();
    let (vm, output) = execute_compiled_script(&program);

    assert_eq!(output.borrow().as_slice(), ["4000"]);
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "countNegative")
        })
        .unwrap();
    let views = vm
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .expect("main program lane views");
    let view = views
        .get(function_id)
        .and_then(super::super::program_store::derived_lane_view)
        .expect("hot countNegative loop lane view");
    assert_eq!(view.osr_diagnostics().currently_compiled_sites, 1);
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_float_unary_uses_shared_number_denotation() {
    let program = Engine::compile(crate::ExecutionRequest::script(
        r#"
          function negate(value) {
            let index = 0;
            while (index < 9999) {
              value = -value;
              index++;
            }
            return value;
          }
          for (let call = 0; call < 100; call++) negate(0.5);
          if (negate(0.5) !== -0.5) throw Error('float negation');
          if (!Object.is(negate(0), -0)) throw Error('negative zero');
          if (negate(-2147483648) !== 2147483648) throw Error('int32 minimum');
          print('ok');
        "#,
        "osr-shared-number-unary.js",
    ))
    .unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();

    assert_eq!(output.borrow().as_slice(), ["ok"]);
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "negate")
        })
        .unwrap();
    let osr = main_osr(&vm, function_id);
    assert_eq!(
        osr.admitted_sites,
        1,
        "OSR analysis rejected the unary loop ({} rejection sites)",
        osr.analysis_rejections.len()
    );
    assert_eq!(
        osr.currently_compiled_sites, 1,
        "unary loop did not compile natively (admitted: {})",
        osr.admitted_sites
    );
}
