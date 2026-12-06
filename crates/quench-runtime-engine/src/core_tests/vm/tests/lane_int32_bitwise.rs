//! VM regressions: lane int32 bitwise.

use super::*;

/// The `source` text of `double_constant_operator_pairs_keep_two_roundings`.
const DOUBLE_CONSTANT_OPERATOR_PAIRS_KEEP_TWO_ROUNDINGS_SOURCE: &str = r#"
      var out = [];
      function show(x) { return Object.is(x, -0) ? "-0" : String(x); }
      function mulAdd(x, y) { return x * 0.999 + y; }
      function addMul(x, y) { return (x + 0.5) * y; }
      function subDiv(x, y) { return y / (x - 1.25); }
      function divSub(x, y) { return x / 0.1 - y; }
      function scaled(x) { var t = x * 2.5; return t + t; }
      function loop(n) { var acc = 0; for (var i = 0; i < n; i++) acc = acc * 0.999 + i; return acc; }
      for (var k = 0; k < 400; k++) { mulAdd(k, k); addMul(k, k); subDiv(k, k); divSub(k, k); scaled(k); }
      var vals = [-0, 1, 0.1, NaN, Infinity, -Infinity, 5e-324, 1.7976931348623157e308, "2", null, 7n];
      for (var x of vals) {
        for (var y of [-0, 1e-320, -1]) {
          var row = [];
          for (var f of [mulAdd, addMul, subDiv, divSub]) {
            try { row.push(show(f(x, y))); } catch (e) { row.push(e.constructor.name); }
          }
          try { row.push(show(scaled(x))); } catch (e) { row.push(e.constructor.name); }
          out.push(row.join(" "));
        }
      }
      // Two roundings, never a fused multiply-add: 0.1 * 0.999 + -0.0999 is not the fused result.
      out.push(show(mulAdd(0.1, -0.0999)), show(mulAdd(1 / 3, -1 / 3)), show(mulAdd(1e308, 1e308)));
      // Subnormal products round once before the sum.
      out.push(show(mulAdd(5e-324, 0)), show(mulAdd(1.5e-323, 0)), show(mulAdd(-5e-324, -0)), show(scaled(5e-324)));
      out.push(loop(1000).toFixed(6), loop(10));
      print(out.join("|"));
    "#;

#[test]
fn double_constant_operator_pairs_keep_two_roundings() {
    // An operator with a double constant runs without an integer step
    // (`lane_operator_double_constant`), and with the operator after it as one record
    // (`lane_operator_constant_pair`) that rounds each result as the two records do: signed
    // zero, NaN, the infinities, subnormals, the largest double, coercible and BigInt operands,
    // and a sum no fused multiply-add would give keep Number semantics. Expected value is
    // Node's (v22).
    let source = DOUBLE_CONSTANT_OPERATOR_PAIRS_KEEP_TWO_ROUNDINGS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(
        source,
        "double_constant_operator_pairs_keep_two_roundings.js",
    )
    .unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "-0 -0 0 0 -0|1e-320 5e-321 -8e-321 -1e-320 -0|-1 -0.5 0.8 1 -0|0.999 -0 0 10 5|0.999 1.5e-320 -4e-320 10 5|-0.0010000000000000009 -1.5 4 11 5|0.0999 -0 0 1 0.5|0.0999 6e-321 -8.696e-321 1 0.5|-0.9001 -0.6 0.8695652173913044 2 0.5|NaN NaN NaN NaN NaN|NaN NaN NaN NaN NaN|NaN NaN NaN NaN NaN|Infinity NaN -0 Infinity Infinity|Infinity Infinity 0 Infinity Infinity|Infinity -Infinity -0 Infinity Infinity|-Infinity NaN 0 -Infinity -Infinity|-Infinity -Infinity -0 -Infinity -Infinity|-Infinity Infinity 0 -Infinity -Infinity|5e-324 -0 0 5e-323 2e-323|1.0005e-320 5e-321 -8e-321 -9.95e-321 2e-323|-1 -0.5 0.8 1 2e-323|1.7958954417274534e+308 -0 -0 Infinity Infinity|1.7958954417274534e+308 1.7976731214730533e-12 0 Infinity Infinity|1.7958954417274534e+308 -1.7976931348623157e+308 -5.562684646268003e-309 Infinity Infinity|1.998 -0 -0 20 10|1.998 2.05e-319 1.3335e-320 20 10|0.998 -20.5 -1.3333333333333333 21 10|0 -0 0 0 0|1e-320 5e-321 -8e-321 -1e-320 0|-1 -0.5 0.8 1 0|TypeError TypeError TypeError TypeError TypeError|TypeError TypeError TypeError TypeError TypeError|TypeError TypeError TypeError TypeError TypeError|0|-0.00033333333333335213|Infinity|5e-324|1.5e-323|-5e-324|2e-323|367695.424771|44.880209748209886"
        ]
    );
}

#[test]
fn integer_constant_operands_and_counter_loops_keep_number_semantics() {
    // An integer constant operand is proved once (`lane_operator_integer_constant`), an `i32`
    // overflow boxes its double inline (`Value::overflowed_integer`), and a loop's counter
    // test reads the update's integer (`lane_inc_dec_loop` of `COUNTER`): signed zero, the
    // `i32` bounds, doubles, strings, NaN, booleans, null, undefined and a BigInt operand,
    // counters past both `i32` bounds and a double counter keep Number semantics. Expected
    // value is Node's (v22).
    let source = r#"
      var out = [];
      function f(x) { return [x | 0, x + 1, x * 3, x - 7, x % 5, x / 2, x << 2]; }
      var vals = [5, -0, 2147483647, -2147483648, 1.5, "a", 1e10, NaN, true, null, undefined, 3n];
      for (var k = 0; k < 400; k++) f(k);
      for (var v of vals) { try { out.push(f(v).map(String).join(",")); } catch (e) { out.push(e.constructor.name); } }
      var s = 0, i;
      for (i = 2147483640; i < 2147483650; i++) s += i;
      out.push(s, i);
      for (i = -2147483640; i > -2147483650; i--) s += i;
      out.push(s, i);
      for (i = 0.5; i < 5; i++) s += i;
      out.push(s, i);
      var a = 2147483647; for (var j = 0; j < 3; j++) { a = a + 1; } out.push(a);
      var m = 65536; for (j = 0; j < 3; j++) { m = m * 65536; } out.push(m);
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "integer-constant-operands.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "5,6,15,-2,0,2.5,20|0,1,0,-7,0,0,0|2147483647,2147483648,6442450941,2147483640,2,1073741823.5,-4|-2147483648,-2147483647,-6442450944,-2147483655,-3,-1073741824,0|1,2.5,4.5,-5.5,1.5,0.75,4|0,a1,NaN,NaN,NaN,NaN,0|1410065408,10000000001,30000000000,9999999993,0,5000000000,1345294336|0,NaN,NaN,NaN,NaN,NaN,0|1,2,3,-6,1,0.5,4|0,1,0,-7,0,0,0|0,NaN,NaN,NaN,NaN,NaN,0|TypeError|21474836445|2147483650|0|-2147483650|12.5|5.5|2147483650|18446744073709552000"
        ]
    );
}

#[test]
fn shared_number_arithmetic_maps_all_four_numeric_operators() {
    use super::super::operations::NumberArithmetic;
    use oxc_ast::ast::BinaryOperator;

    for (operator, expected) in [
        (BinaryOperator::Addition, NumberArithmetic::Add),
        (BinaryOperator::Subtraction, NumberArithmetic::Subtract),
        (BinaryOperator::Multiplication, NumberArithmetic::Multiply),
        (BinaryOperator::Division, NumberArithmetic::Divide),
    ] {
        assert_eq!(
            NumberArithmetic::from_operator(operator as u32),
            Some(expected)
        );
    }
    assert_eq!(
        NumberArithmetic::from_operator(BinaryOperator::Equality as u32),
        None
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_tagged_int32_bitwise_ops_fall_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_TAGGED_INT32_BITWISE_OPS_FALL_BACK_EXACTLY_SOURCE,
        "js-lane-int32-bitwise.js",
        &["result"],
    );
}

#[test]
fn lane_bitwise_operands_take_to_int32_of_doubles_like_the_interpreter() {
    // A double's ToInt32 is its truncation modulo 2^32 natively below 2^63 in magnitude;
    // larger magnitudes, infinities and NaN leave, and every one matches the interpreter.
    let source = r#"(function () {
      function toInt(xs, scale) { var s = 0; for (var i = 0; i < xs.length; i++) s = (s + ((xs[i] * scale) | 0)) | 0; return s; }
      function bits(x) { return ((x | 0) + (x ^ 0) + (x & -1) + (x << 0)) * 4294967296 + (x >>> 0); }
      var xs = [1.5, -1.5, -0.5, 2147483647.9, -2147483648.9, 4294967301.25, 9007199254740993,
        -9007199254740993, 1e19, -1e19, 1e300, NaN, Infinity, -Infinity, -0];
      var total = 0;
      for (var k = 0; k < 3000; k++) total = toInt(xs, 1) + bits(xs[k % xs.length] * 1);
      for (var j = 0; j < xs.length; j++) total += bits(xs[j] * 1);
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert!(run.outcome.answer.is_some());
}

#[test]
fn lane_int_stores_to_packed_objects_keep_their_narrow_form_like_the_interpreter() {
    // An int32 stored to a packed object's inline slot is written as its narrow word; a
    // value past the narrow range, an object with extras (a prototype) and a widened slot
    // take the VM's store.
    let source = r#"(function () {
      function C(v) { this.count = v; this.step = 1; }
      function bump(c, n, d) { for (var i = 0; i < n; i++) c.count = (c.count + d) | 0; return c.count; }
      var a = new C(0), b = new C(536870900), proto = new C(-536870920), child = Object.create(proto), total = 0;
      for (var k = 0; k < 2000; k++) {
        total = (total + bump(a, 50, k & 1 ? 3 : -2) + bump(b, 3, 7) + bump(proto, 3, -5)) | 0;
      }
      total = (total + child.count) | 0;
      a.count = 0.5;
      for (var k = 0; k < 100; k++) total = (total + bump(a, 5, 1)) | 0;
      globalThis.answer = total + a.count + b.count - proto.count;
    })();"#;
    let program = Engine::specialize(source, "lane-narrow-stores.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.program_state.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        assert_eq!(vm.core.heap.unrepresented_slots(), 0);
        let global = vm.core.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
    }
    // Node's answer for the same program.
    assert_eq!(answers, [Some(598804650.0); 2]);
}

/// The program source of `lane_raw_sums_of_element_reads_store_canonical_numbers`.
const LANE_RAW_SUMS_OF_ELEMENT_READS_STORE_CANONICAL_NUMBERS_SOURCE: &str = r#"
      function run(x, out, n) {
        for (var i = 1; i < n - 3; i++) {
          var k = i - 1;
          out[i] = x[++k] + x[++k] + x[++k] + x[++k];
        }
      }
      var n = 64, x = [], out = [];
      for (var i = 0; i < n; i++) { x.push(i % 7 == 3 ? Infinity : i % 7 == 4 ? -Infinity : (i % 2 ? 0.5 : 1.5)); out.push(0); }
      for (var r = 0; r < 3000; r++) run(x, out, n);
      var keys = new Map(), ints = 0, nans = 0, same = 0;
      for (var i = 1; i < n - 3; i++) {
        var v = out[i];
        keys.set(v, 1);
        if (v === (v | 0)) ints++;
        if (v !== v) nans++;
        if (Object.is(v, NaN)) same++;
      }
      globalThis.answer = keys.size * 1000000 + ints * 10000 + nans * 100 + same;
    "#;

#[test]
fn lane_raw_sums_of_element_reads_store_canonical_numbers() {
    // Chained sums of element reads keep raw double intermediates (`raw_results`), a NaN
    // as the machine leaves it; what is stored, compared or used as a key is canonical: an
    // integral sum is an int (=== and Map keys), a NaN is the one NaN (Map and Object.is).
    let source = LANE_RAW_SUMS_OF_ELEMENT_READS_STORE_CANONICAL_NUMBERS_SOURCE;
    let program = Engine::specialize(source, "lane-raw-sums.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.program_state.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        let global = vm.core.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
    }
    // Node's answer for the same program.
    assert_eq!(answers, [Some(4162727.0); 2]);
}

#[test]
fn lane_bitwise_operands_typed_by_tags_take_to_int32_like_the_interpreter() {
    // A bitwise operand only its tag types is its int where the tag says so, else its
    // Number's ToInt32: doubles, NaN, infinities and values past 2^31 and 2^63.
    let source = r#"(function () {
      var MASK = 4, SHIFT = 3;
      function held(o) { return ((o.state & MASK) != 0 ? 1 : 0) + ((o.state | 0) >> SHIFT) + (o.state ^ MASK); }
      var vals = [5, 4, 0, 2.5, -7.75, NaN, Infinity, -Infinity, 2147483648.5, -2147483649, 1e19, 9007199254740993, -0];
      var total = 0;
      for (var k = 0; k < 4000; k++) total = (total * 3 + held({ state: vals[k % vals.length] })) % 1000003;
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(-558229.0));
}

#[test]
fn lane_int_arithmetic_wraps_and_bounds_inductions_like_the_interpreter() {
    // A sum only `| 0` reads wraps without an overflow exit; an increment its loop's `i < n`
    // bounds runs without one; one no test bounds keeps it and overflows to a double.
    let source = r#"(function () {
      function wrapAdd(a, n) { var s = a; for (var i = 0; i < n; i++) s = (s + 2147483000) | 0; return s; }
      function wrapSub(a, n) { var s = a; for (var i = 0; i < n; i++) s = (s - 2147483000) | 0; return s; }
      function nearMax(start, bound) { var c = 0; for (var i = start; i < bound; i++) c = (c + 1) | 0; return c * 4294967296 + i; }
      function unbounded(start, n) { var i = start, c = 0; while (c < n) { i++; c++; } return i; }
      var total = 0;
      for (var r = 0; r < 3000; r++) {
        total = wrapAdd(r, 7) + wrapSub(-r, 7) + nearMax(2147483640, 2147483647) + unbounded(2147483645, 5);
      }
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(
        run.outcome.answer_number(),
        Some(2147482111.0 - 2147482111.0 + 7.0 * 4294967296.0 + 2147483647.0 + 2147483650.0)
    );
}

#[test]
fn lane_int32_truncated_sums_match_node() {
    // `(a + b) | 0` and `(a - b) | 0` run as one record (`lane_operator_int32`) whose int32
    // operands wrap; overflowing, fractional, NaN, string, BigInt-free primitive and
    // `valueOf` operands, and a sum whose register stays live, keep the operators' own
    // results (expected values from Node).
    let source = r#"
      function wrap(a, b) {
        var s = 0, d = 0, k = 0, kept = 0, t = "";
        for (var i = 0; i < 3000; i++) {
          s = (s + a[i & 7]) | 0;
          d = (d - b[i & 7]) | 0;
          k = (k + 2147483000) | 0;
          var sum = kept + i;
          kept = (sum + 1) | 0;
          t = (sum - 1) | 0;
        }
        return [s, d, k, kept, t, sum].join(",");
      }
      print(wrap([1, 2, 3, 4, 5, 6, 7, 8], [8, 7, 6, 5, 4, 3, 2, 1]));
      print(wrap([2147483647, -2147483648, 1, -1, 0, 7, 9, 11], [-2147483648, 2147483647, 3, 3, 3, 3, 3, 3]));
      print(wrap([0.5, 1.5, 1e10, -0, NaN, Infinity, 3, 4], [1, 2, 3, 4, 5, 6, 7, 8]));
      print(wrap(["1", "2", 3, 4, 5, 6, 7, 8], [true, null, undefined, {}, [], 1n === 1n, "x", 1]));
      var vo = { valueOf: function () { return 2147483647; } };
      print(wrap([vo, vo, vo, vo, 1, 1, 1, 1], [vo, 1, vo, 1, vo, 1, vo, 1]));
    "#;
    assert_eq!(
        leaf_call_output(source, "int32-sums.js").0,
        [
            "13500,-13500,-1944000,4501500,4501498,4501499",
            "9750,-6375,-1944000,4501500,4501498,4501499",
            "7,-13500,-1944000,4501500,4501498,4501499",
            "1000583613,-1,-1944000,4501500,4501498,4501499",
            "0,0,-1944000,4501500,4501498,4501499",
        ]
    );
}

#[test]
fn lane_returning_operators_keep_binary_semantics() {
    // A returning arithmetic `Binary` decided per operator (`returning_operator_row`, and its
    // `returning_operator_miss` for the rest) gives
    // integers, other Numbers, concatenations, BigInts and a `valueOf` the values the general
    // `Binary` gives (expected values from Node).
    let source = r#"
      function add(a, b) { return a + b; }
      function sub1(a) { return a - 1; }
      function or0(a) { return a | 0; }
      function shr(a, b) { return a >>> b; }
      function run() {
        var s = 0, t = "", u = 0n;
        for (var i = 0; i < 3000; i++) {
          s = add(s, sub1(i)) | 0;
          s = (s + or0(i * 1.5) + shr(-i, 28)) | 0;
        }
        t = add("a", 1) + add(1.5, 0.25) + add(true, 1);
        u = add(2n ** 64n, 1n);
        var v = add({ valueOf: function () { return 40; } }, 2);
        return s + " " + t + " " + u + " " + v + " " + sub1("7") + " " + or0(2 ** 32 + 5);
      }
      print(run());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "returning-operators.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["11287485 a11.752 18446744073709551617 42 6 5"]
    );
}
