//! VM regressions: osr array growth.

use super::*;

/// The alias-lifetime program: array expansion under coercions, throws and collections.
const ALIAS_LIFETIMES_SOURCE: &str = r#"
      function expandWords(seed, count) {
        const words = seed.slice();
        const width = seed.length;
        for (let i = width; i < count; i++) {
          let value = words[i - 1];
          if (i % width === 0) value = (value << 8) ^ (value >>> 24);
          words[i] = words[i - width] ^ value;
        }
        return words[count - 1];
      }
      let checksum = 0;
      for (let call = 0; call < 40; call++)
        checksum = (checksum + expandWords([call + 1, 3, 7, 15], 65) * (call + 1)) | 0;
      print(checksum);
      let coercions = 0;
      const value = { valueOf() { coercions++; $262.gc(); return 15; } };
      print(expandWords([1, 3, 7, value], 8));
      print(coercions);
      const thrown = {};
      let throws = 0;
      let same = false;
      try {
        expandWords([1, 3, 7, { valueOf() { throws++; $262.gc(); throw thrown; } }], 8);
      } catch (error) { same = error === thrown; }
      print(throws);
      print(same);
      globalThis.lifetimeSeed = [1, 3, 7, 15];
      print(expandWords(lifetimeSeed, 65));
      "#;

/// The index of the function named `name` in `program`.
fn function_index_named(program: &crate::bytecode::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_array_alias_lifetimes_preserve_coercion_throw_and_collection() {
    crate::vm::tier_policy::force_admission();
    let program =
        Engine::specialize(ALIAS_LIFETIMES_SOURCE, "osr-array-alias-lifetimes.js").unwrap();
    let function_id = function_named(&program, "expandWords");
    let expected = interpreted_alias_outputs(&program);
    let mut vm = compiled_alias_outputs(&program, &expected);
    let native_runs = |vm: &Vm| {
        vm.programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .unwrap()
            .get(function_id)
            .and_then(super::super::program_store::derived_lane_view)
            .unwrap()
            .osr_diagnostics()
            .native_region_runs
    };
    let before = native_runs(&vm);
    assert!(
        before > 0,
        "array/numeric lifetime loop must execute a native body"
    );
    vm.collect_now(&program);
    let (function, seed) = globals_after_collection(&mut vm);
    let result = first_expansion_call(&mut vm, &program, function, seed);
    assert_eq!(
        result,
        Value::number(expected.borrow().last().unwrap().parse().unwrap())
    );
    assert!(
        native_runs(&vm) > before,
        "native entry must recover after collection"
    );
    // Check native recovery before growth exits exhaust the unchanged tier budget,
    // then exercise that budget and its interpreter continuation without resetting it.
    assert_repeated_calls(&mut vm, &program, function, seed, result);
}

/// Runs the program in the interpreter and checks its recorded outputs.
fn interpreted_alias_outputs(
    program: &crate::bytecode::ResidualProgram,
) -> Rc<RefCell<Vec<String>>> {
    let expected = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(expected.clone()).with_test262());
    interpreter.execute(program).unwrap();
    assert_eq!(
        expected.borrow().as_slice(),
        ["2080387084", "3850", "3", "1", "true", "16777231"]
    );
    expected
}

/// Runs the program compiled and checks it against the interpreter's outputs.
fn compiled_alias_outputs(
    program: &crate::bytecode::ResidualProgram,
    expected: &Rc<RefCell<Vec<String>>>,
) -> Vm {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(program).unwrap();
    assert_eq!(*output.borrow(), *expected.borrow());
    vm
}

/// The `expandWords` function and the lifetime seed, after a collection.
fn globals_after_collection(vm: &mut Vm) -> (Value, Value) {
    let function_atom = vm.intern_atom("expandWords");
    let function = vm.own_property(vm.realm.globals, function_atom).unwrap();
    let seed_atom = vm.intern_atom("lifetimeSeed");
    let seed = vm.own_property(vm.realm.globals, seed_atom).unwrap();
    (function, seed)
}

/// One call of `function` on the lifetime seed, which the compiled entry must answer.
fn first_expansion_call(
    vm: &mut Vm,
    program: &crate::bytecode::ResidualProgram,
    function: Value,
    seed: Value,
) -> Value {
    vm.call_value(
        program,
        function,
        Value::UNDEFINED,
        &[seed, Value::number(65.0)],
    )
    .unwrap()
}

/// Repeats the call past the tier budget: every answer is the first one.
fn assert_repeated_calls(
    vm: &mut Vm,
    program: &crate::bytecode::ResidualProgram,
    function: Value,
    seed: Value,
    result: Value,
) {
    for _ in 0..200 {
        assert_eq!(
            vm.call_value(
                program,
                function,
                Value::UNDEFINED,
                &[seed, Value::number(65.0)]
            )
            .unwrap(),
            result
        );
    }
}

#[test]
#[cfg(not(quench_profiled))]
/// The growth program: an append loop whose receiver aliases its arguments.
const GROWTH_ALIASES_SOURCE: &str = r#"
      function growAliases(a, b, reader, count) {
        let sum = 0;
        for (let i = a.length; i < count; i++) {
          if (i % 2 === 1) a[i] = i + 3;
          else a[i] = i + 7;
          b[0] = i * 3;
          sum = (sum + reader[0] + a[i]) | 0;
        }
        return sum;
      }
      let checksum = 0;
      for (let call = 0; call < 32; call++) {
        const a = [1, 2, 3, 4];
        checksum = (checksum + growAliases(a, a, a, 3000)) | 0;
      }
      print(checksum);
      globalThis.growthSeed = [1, 2, 3, 4];
    "#;

fn shared_osr_append_growth_refreshes_aliases_and_recovers_gc_debt() {
    let source = GROWTH_ALIASES_SOURCE;
    let program = Engine::specialize(source, "osr-append-alias-gc.js").unwrap();
    let function_id = function_index_named(&program, "growAliases");
    let (mut vm, expected) = run_interpreted_and_compiled(&program);
    let native_runs = |vm: &Vm| {
        vm.programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .unwrap()
            .get(function_id)
            .and_then(super::super::program_store::derived_lane_view)
            .unwrap()
            .osr_diagnostics()
            .native_region_runs
    };
    let before_runs = native_runs(&vm);
    assert!(before_runs > 0, "aliasing growth must execute natively");
    vm.collect_now(&program);
    let (function, seed) = growth_seed_values(&mut vm);
    let epoch = vm.heap.collection_epoch();
    let result = grow_past_collection_debt(&mut vm, &program, function, seed);
    let expected_sum: i32 = (4..6000)
        .map(|i| i * 3 + i + if i & 1 == 1 { 3 } else { 7 })
        .sum();
    assert_eq!(result, Value::integer(expected_sum));
    assert!(
        native_runs(&vm) > before_runs,
        "growth after debt must retain native reachability"
    );
    assert!(
        vm.heap.collection_epoch() > epoch,
        "growth debt must reach a rooted VM safepoint"
    );
    let elements = vm.heap.record_array(seed).unwrap().elements();
    assert_eq!(elements.len(), 6000);
    assert_eq!(elements[0], Value::integer(5999 * 3));
    assert_eq!(elements[5999], Value::integer(6002));
}

fn run_interpreted_and_compiled(
    program: &crate::bytecode::ResidualProgram,
) -> (Vm, Rc<RefCell<Vec<String>>>) {
    let expected = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(expected.clone()));
    interpreter.execute(&program).unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(*output.borrow(), *expected.borrow());
    (vm, expected)
}

fn growth_seed_values(vm: &mut Vm) -> (Value, Value) {
    let function_atom = vm.intern_atom("growAliases");
    let function = vm.own_property(vm.realm.globals, function_atom).unwrap();
    let seed_atom = vm.intern_atom("growthSeed");
    let seed = vm.own_property(vm.realm.globals, seed_atom).unwrap();
    (function, seed)
}

fn grow_past_collection_debt(
    vm: &mut Vm,
    program: &crate::bytecode::ResidualProgram,
    function: Value,
    seed: Value,
) -> Value {
    vm.heap.make_collection_due_after_growth_for_test();
    let result = vm
        .call_value(
            &program,
            function,
            Value::UNDEFINED,
            &[seed, seed, seed, Value::integer(6000)],
        )
        .unwrap();
    result
}

/// The program of the key-effects append growth test.
const KEY_EFFECTS_SOURCE: &str = r#"
      function writeAt(a, key) {
        'use strict';
        let count = 0;
        for (let i = 0; i < 128; i++) { count++; a[key] = i; }
        return count;
      }
      let total = 0;
      for (let warm = 0; warm < 32; warm++) total += writeAt([1, 2], 2);
      let calls = 0;
      const a = [1, 2];
      const key = { toString() { calls++; $262.gc(); return '2'; } };
      print(writeAt(a, key) + ',' + calls + ',' + a[2]);
      const marker = {};
      let throws = 0;
      try { writeAt(a, { toString() { throws++; $262.gc(); throw marker; } }); }
      catch (error) { print(error === marker); }
      print(throws);
      for (const key of [-1, 1.5, -0, 2147483647]) {
        const target = [3, 4];
        print(writeAt(target, key) + ',' + target[key]);
      }
      for (const target of [Object.freeze([1, 2]), Object.preventExtensions([1, 2])]) {
        try { writeAt(target, 2); print('missed throw'); }
        catch (error) { print(error instanceof TypeError); }
      }
      let setters = 0;
      const inherited = [1, 2];
      Object.setPrototypeOf(inherited, { set 2(value) { setters++; if (value === 7) throw marker; } });
      try { writeAt(inherited, 2); }
      catch (error) { print((error === marker) + ',' + setters); }
      const original = [1, 2];
      const copy = original.slice();
      writeAt(copy, 2);
      print(original.length + ',' + copy.length + ',' + copy[2]);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_append_growth_preserves_key_effects_and_rejected_receivers() {
    let source = KEY_EFFECTS_SOURCE;
    let program = Engine::specialize(source, "osr-append-key-effects.js").unwrap();
    let expected = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(expected.clone()).with_test262());
    interpreter.execute(&program).unwrap();
    assert_eq!(
        expected.borrow().as_slice(),
        [
            "128,128,127",
            "true",
            "1",
            "128,127",
            "128,127",
            "128,127",
            "128,127",
            "true",
            "true",
            "true,8",
            "2,3,127"
        ]
    );
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(*output.borrow(), *expected.borrow());
}

/// The program of the hole-filling append test.
const HOLES_SOURCE: &str = r#"
      function grow(n) {
        var a = [];
        for (var i = 0; i < n; i++) a[i] = i * 3;
        var h = [];
        h[n - 1] = 1;
        for (var j = n - 2; j >= 0; j--) h[j] = j & 7;
        var s = 0;
        for (var k = 0; k < n; k++) s = (s + a[k] + h[k]) | 0;
        return s + " " + a.length + " " + h.length;
      }
      var out;
      for (var c = 0; c < 200; c++) out = grow(2000);
      var seen = 0;
      Object.defineProperty(Array.prototype, 5, { set(v) { seen += v + 1; }, configurable: true });
      var late = grow(2000);
      delete Array.prototype[5];
      print(out + " | " + late + " " + seen);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_appends_and_fills_holes_in_place() {
    // The loops append at the length while the backing has room and fill holes below it.
    // Once a prototype holds an index, the entry declines, and the setter it defines runs.
    let source = HOLES_SOURCE;
    let program = Engine::specialize(source, "osr-append.js").unwrap();
    let function_id = function_index_named(&program, "grow");
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();

        assert_eq!(
            output.borrow().as_slice(),
            ["6003994 2000 2000 | 6003934 2000 2000 22"],
            "{policy:?}"
        );
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        assert!(
            osr.native_region_runs > 0,
            "no native run under {policy:?}: {osr:?}"
        );
        // A store leaves only where the backing is full, once per capacity growth.
        assert!(
            osr.exits < osr.native_region_runs,
            "appends left native code under {policy:?}: {osr:?}"
        );
    }
}

/// The program of the stencil wavefront test.
const WAVEFRONT_SOURCE: &str = r#"
      function bump(x) { x[0] = x[0] + 1; }
      function sweep(x, x0, a, c, width, height, rowSize, sweeps) {
        var invC = 1 / c;
        for (var k = 0; k < sweeps; k++) {
          for (var j = 1; j <= height; j++) {
            var lastRow = (j - 1) * rowSize, currentRow = j * rowSize, nextRow = (j + 1) * rowSize;
            var lastX = x[currentRow];
            ++currentRow;
            for (var i = 1; i <= width; i++)
              lastX = x[currentRow] = (x0[currentRow] + a * (lastX + x[++currentRow] + x[++lastRow] + x[++nextRow])) * invC;
          }
          bump(x);
        }
      }
      function make(n, f) { var a = []; for (var i = 0; i < n; i++) a.push(f(i)); return a; }
      function digest(x) { var h = 0; for (var i = 0; i < x.length; i++) h = (h * 31 + (Object.is(x[i], -0) ? 7 : x[i] !== x[i] ? 11 : Math.floor(x[i] * 4096))) | 0; return h; }
      var log = [], out = [];
      function run(width, height, a, c, fill, fill0, alias, poke) {
        var rowSize = width + 2, n = rowSize * (height + 2);
        var x = make(n, fill), x0 = alias ? x : make(n, fill0);
        if (poke) x[3 * rowSize + 4] = { valueOf: function () { log.push("valueOf"); return 2; } };
        for (var r = 0; r < 40; r++) sweep(x, x0, a, c, width, height, rowSize, 3);
        out.push(digest(x));
      }
      run(8, 6, 1, 4, function (i) { return (i % 7) * 0.25 + 0.5; }, function (i) { return (i % 5) * 0.125; }, false, false);
      run(8, 7, 1, 4, function (i) { return (i % 7) * 0.25 + 0.5; }, function (i) { return (i % 5) * 0.125; }, false, false);
      run(6, 4, 0, 1, function (i) { return i % 3; }, function (i) { return i % 9 - 4; }, false, false);
      run(6, 4, 1, 3, function (i) { return i === 20 ? NaN : -0; }, function (i) { return i % 4 ? -0 : 0; }, false, false);
      run(8, 6, 1, 4, function (i) { return (i % 7) * 0.25 + 0.5; }, function (i) { return (i % 5) * 0.125; }, false, true);
      run(8, 6, 0.5, 2.5, function (i) { return (i % 7) * 0.25 + 0.5; }, null, true, false);
      print(out.join(" ") + " " + log.length);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_wavefront_pairs_keep_stencil_sweep_results() {
    // A Gauss-Seidel sweep's row loop runs natively: each case reads what program order
    // reads, bit for bit: an odd last row, integral results,
    // signed zeros and NaN, an element whose `valueOf` runs (which restores the pair and
    // leaves for the general path), and an array read and written as one (not entered).
    let source = WAVEFRONT_SOURCE;
    let expected = ["2081041934 -575006534 -311107584 -869203481 2081041934 -1370797326 2"];
    let program = Engine::specialize(source, "osr-wavefront.js").unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted.borrow().as_slice(), expected);
    let function_id = function_index_named(&program, "sweep");
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{policy:?}");
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        assert!(
            osr.native_region_runs > 0,
            "no native sweep under {policy:?}: {osr:?}"
        );
    }
}

/// The program of the full-backing append test.
const FULL_BACKING_SOURCE: &str = r#"
      function fill(n) {
        var a = [];
        for (var i = 0; i < n; i++) a[i] = (i * 7 + 3) & 255;
        return a;
      }
      var sum = 0;
      for (var k = 0; k < 3000; k++) {
        var a = fill(40 + (k & 7));
        sum = (sum * 31 + a[a.length - 1] + a.length) | 0;
      }
      print(sum);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_appends_past_a_full_backing_keep_the_region_native() {
    // Each call appends to a fresh array past its backing's capacity (V8-v7 Crypto's
    // `bnpMultiplyTo` into a new `BigInteger`): the general path grows the backing and the
    // region keeps running natively, through more such exits than a region may take of
    // values leaving the subset.
    let source = FULL_BACKING_SOURCE;
    let program = Engine::specialize(source, "osr-append-grow.js").unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    let expected = interpreted.borrow().clone();
    let function_id = function_index_named(&program, "fill");
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(*output.borrow(), expected, "{policy:?}");
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        // The lane path enters the loop once per call and leaves only where a reserve or
        // collection debt needs the VM; the old lowering re-entered at each capacity growth.
        assert!(
            osr.native_region_runs > 0,
            "fill left native code under {policy:?}: {osr:?}"
        );
        assert!(osr.exits < osr.native_region_runs, "{policy:?}: {osr:?}");
    }
}
