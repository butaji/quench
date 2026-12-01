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

#[path = "osr_array_growth/fills_and_windows.rs"]
mod fills_and_windows;
