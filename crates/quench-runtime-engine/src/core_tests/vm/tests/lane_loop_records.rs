//! VM regressions: lane loop records.

use super::*;

#[cfg(not(quench_profiled))]
#[test]
fn lane_dynamic_properties_run_with_shared_vm_semantics() {
    assert_lane_matches_interpreter(
        LANE_DYNAMIC_PROPERTIES_RUN_WITH_SHARED_VM_SEMANTICS_SOURCE,
        "js-jit-general.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_returned_number_relations_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function equal(a, b) { return a == b; }
      function strict(a, b) { return a === b; }
      function less(a, b) { return a < b; }
      for (let i = 0; i < 64; i++) {
        if (!equal(i, i) || !strict(i, i) || !less(i, i + 1)) throw Error('number relation');
      }
      if (!strict(0, -0) || strict(NaN, NaN) || less(NaN, 1)) throw Error('number edges');
      let calls = 0;
      const object = { valueOf() { calls++; return 4; } };
      if (!equal(object, 4) || calls !== 1) throw Error('coercion fallback');
      if (!equal(4n, 4n) || strict(4n, 4) || !less(3n, 4n)) throw Error('bigint fallback');
    "#,
        "js-jit-return-relation.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_loop_backedges_resume_vm_operations() {
    assert_lane_matches_interpreter(
        r#"
      function sum(values) {
        let total = 0;
        let index = 0;
        do {
          try { total += values[index]; }
          catch (error) { total += 0; }
          index++;
        } while (index < values.length);
        return total;
      }
      var result = 0;
      for (let run = 0; run < 48; run++) result = sum([1, 2, 3, 4]);
      if (result !== 10) throw Error('loop result');
    "#,
        "js-jit-general-loop.js",
        &["result"],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_frameless_arrow_loop_keeps_its_result() {
    assert_lane_matches_interpreter(
        r#"
          function invoke() {
            let count = 1000;
            const countDown = () => {
              while (count > 0) count--;
              return count;
            };
            countDown(); count = 1000;
            countDown(); count = 1000;
            countDown(); count = 1000;
            countDown(); count = 1000;
            countDown(); count = 1000;
            countDown(); count = 1000;
            countDown(); count = 1000;
            return countDown();
          }
          var result = invoke();
          if (result !== 0) throw Error('frameless loop result');
        "#,
        "js-jit-frameless-arrow-loop-owner.js",
        &["result"],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_loop_inside_a_compiled_region_keeps_its_result() {
    assert_lane_matches_interpreter(
        r#"
      function sum(count) {
        let total = 0;
        for (let index = 0; index < count; index++) total += index;
        return total;
      }
      var result = sum(1000000) + sum(1000000);
      if (result !== 999999000000) throw Error('OSR priced handoff result');
    "#,
        "js-jit-general-osr-priced-work.js",
        &["result"],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_inlined_helper_loop_keeps_its_result() {
    assert_lane_matches_interpreter(
        r#"
          function helper(limit) {
            let total = 0;
            for (let index = 0; index < limit; index++) total += index;
            return total;
          }
          function caller() { return helper(1000000); }
          var result = caller();
          if (result !== 499999500000) throw Error('inlined OSR result');
        "#,
        "js-jit-general-inline-osr-owner.js",
        &["result"],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_rejected_numeric_candidates_keep_frames() {
    assert_lane_matches_interpreter(
        "function add(a, b) { return a + b; } for (let i = 0; i < 48; i++) globalThis.last = add('s', i);",
        "js-jit-rejected-lane.js",
        &["last"],
    );
}

/// The `source` text of `lane_fused_loop_records_fall_back_to_each_step`.
const LANE_FUSED_LOOP_RECORDS_FALL_BACK_TO_EACH_STEP_SOURCE: &str = r#"
      function make() {
        let limit = 4;
        const seen = [];
        function count() { let n = 0; for (let i = 0; i < limit; i++) n += i; return n; }
        function countBig() { let n = 0n; for (let i = 0n; i < 3n; i++) n += i; return n; }
        function chain(a, b, c) { return (a + b) * c; }
        function square(a, b) { const t = a - b; return t * t; }
        function divide(a, b, c) { return a / b - c; }
        function store(x, i, v) { let last; for (let k = 0; k < 2; k++) last = x[i] = v + k; return last; }
        for (let round = 0; round < 3; round++) {
          seen.push(count());
          limit = round === 1 ? 'x' : 6;
          seen.push(String(countBig()));
          seen.push(chain(2, 3, 4), chain(2147483647, 1, 2), chain(0.5, 0.25, 4), chain('a', 1, 2), chain(1n, 2n, 3n));
          seen.push(square(3, 5), square(0.5, 2), 1 / square(-0, 0), chain(-0, -0, 1), divide(7, 2, 1), divide(1, 0, 1), String(divide(0, 0, 1)));
          const plain = [1, 2, 3];
          const holey = [1, , 3];
          const frozen = Object.freeze([1, 2, 3]);
          const typed = new Float64Array(3);
          seen.push(store(plain, 1, 10), plain.join('|'), store(holey, 1, 20), holey.join('|'), store(typed, 2, 0.5), typed.join('|'));
          const accessor = Object.defineProperty([0], 0, { set(v) { this.got = v; }, get() { return 'g'; } });
          seen.push(store(frozen, 0, 5), frozen.join('|'), store({}, 'k', 7), store(accessor, 0, 3), accessor.got, 1 / chain(-0, -0, 1));
        }
        return seen;
      }
      print(make().join(','));
    "#;

#[test]
fn lane_fused_loop_records_fall_back_to_each_step() {
    // A captured loop bound read with its branch, an update with its back edge, a store
    // with the copy of its value and two chained operators each run as one record; a
    // non-number bound, a BigInt counter, a hole, a frozen or typed array, an accessor
    // element, a string or BigInt operand and an int32 overflow each leave a step to its
    // own record, with Node's results.
    let source = LANE_FUSED_LOOP_RECORDS_FALL_BACK_TO_EACH_STEP_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-fused-loop-records.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "6,3,20,4294967296,3,NaN,9,4,2.25,Infinity,0,2.5,Infinity,NaN,11,1|11|3,21,1|21|3,1.5,0|0|1.5,6,1|2|3,8,4,4,-Infinity,15,3,20,4294967296,3,NaN,9,4,2.25,Infinity,0,2.5,Infinity,NaN,11,1|11|3,21,1|21|3,1.5,0|0|1.5,6,1|2|3,8,4,4,-Infinity,0,3,20,4294967296,3,NaN,9,4,2.25,Infinity,0,2.5,Infinity,NaN,11,1|11|3,21,1|21|3,1.5,0|0|1.5,6,1|2|3,8,4,4,-Infinity"
        ]
    );
}

#[test]
fn lane_fused_update_read_and_operator_falls_back_to_each_step() {
    // `t + x[++k]` runs as one record (`lane_update_get_index_operator`); a hole, an
    // inherited element, a non-array, a string, a BigInt and a sum past int32 each
    // leave it to the read or operator record, with Node's results.
    let source = r#"
      function sum(x, k, n) { let t = 0.5; for (let i = 0; i < n; i++) t = t + x[++k]; return t; }
      function diff(x, k, n) { let t = 100; for (let i = 0; i < n; i++) t = x[--k] - t; return t; }
      function prod(x, k, n) { let t = 1; for (let i = 0; i < n; i++) { t = t * x[++k]; t = t / x[k--]; t = x[++k] / 2 * t; } return t; }
      const seen = [];
      const doubles = [0, 1.5, 2.25, -3.125, 4, 5.5, 6.75];
      for (let round = 0; round < 3; round++) {
        seen.push(sum(doubles, 0, 6), diff(doubles, 7, 6), prod(doubles, 0, 3));
      }
      seen.push(sum([0, 1, 'a', 2, , 3], 0, 5));
      const inherited = [0, 1, , 3]; Object.prototype[2] = 40;
      seen.push(sum(inherited, 0, 3)); delete Object.prototype[2];
      seen.push(sum({ 1: 2, 2: 3.5 }, 0, 2), sum([0, 2147483647], 0, 1));
      try { sum([0, 1n], 0, 1); } catch (error) { seen.push(error.constructor.name); }
      seen.push(String(sum([0, -0], -1, 2)), 1 / diff([-0, 0], 2, 2), sum([0, NaN, 1], 0, 2));
      print(seen.join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-update-read-operator.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "17.375,90.875,-1.318359375,17.375,90.875,-1.318359375,17.375,90.875,-1.318359375,1.5a2undefined3,44.5,6,2147483647.5,TypeError,0.5,0.01,NaN"
        ]
    );
}

#[test]
fn lane_loops_that_store_read_other_atoms_once_like_the_interpreter() {
    // A loop that stores keeps reading each atom it stores, on whichever object: one object
    // under two names, a method beside a stored field, a prototype's field under a getter.
    let source = r#"(function () {
      function P(x, y) { this.x = x; this.y = y; }
      P.prototype.get = function () { return this.x; };
      function same(p, q, n) { var s = 0; for (var i = 0; i < n; i++) { q.x = (q.x + 1) | 0; s = (s + p.x) | 0; } return s; }
      function other(p, n) { var s = 0; for (var i = 0; i < n; i++) { p.y = (p.y + p.x) | 0; s = (s + p.get() + p.y) | 0; } return s; }
      function proto(p, n) { var s = 0; for (var i = 0; i < n; i++) { P.prototype.x = i; s = (s + p.get()) | 0; } return s; }
      var a = new P(1, 2), b = new P(3, 4), c = Object.create(P.prototype), total = 0;
      for (var k = 0; k < 3000; k++) {
        total = (total + same(a, k & 1 ? a : b, 20) + other(b, 10)) | 0;
        if (k % 100 == 0) total = (total + proto(c, 5)) | 0;
      }
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(2005786796.0));
}

#[test]
fn lane_loops_read_invariant_fields_once_like_the_interpreter() {
    // A loop that only reads takes its invariant fields on its entry edge: the field may
    // change between runs, another shape or a non-object leaves at the header, a loop that
    // never runs reads nothing the interpreter would not, and a widened slot reads anew.
    let source = r#"(function () {
      function P(x, y) { this.x = x; this.y = y; }
      function Q(x, y) { this.z = 0; this.x = x; this.y = y; }
      function sum(p, n) { var s = 0; for (var i = 0; i < n; i++) s = (s + p.x + p.y) | 0; return s; }
      var p = new P(3, 4), q = new Q(5, 6), total = 0;
      for (var k = 0; k < 3000; k++) { p.x = k & 15; total = (total + sum(k % 7 ? p : q, k & 31)) | 0; }
      total = (total + sum(undefined, 0)) | 0;
      p.y = 0.5;
      for (var k = 0; k < 300; k++) total = (total + sum(p, 9)) | 0;
      p.y = "2";
      for (var k = 0; k < 300; k++) total = (total + sum(p, 3)) | 0;
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(3000684.0));
}

#[test]
fn lane_builtin_rows_keep_builtin_semantics() {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(
        LANE_BUILTIN_ROWS_SOURCE,
        "lane_builtin_rows_keep_builtin_semantics.js",
    )
    .unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), [LANE_BUILTIN_ROWS_EXPECTED]);
}
