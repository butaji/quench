//! VM regressions: osr array reads.

use super::*;
use crate::core_tests::vm::tests::function_named;

/// The program source of `shared_osr_reads_fields_in_a_loop_that_stores_elements`.
const SHARED_OSR_READS_FIELDS_IN_A_LOOP_THAT_STORES_ELEMENTS_SOURCE: &str = r#"
      function fill(src, dst) {
        for (let index = 0; index < src.n; index++) dst[index] = index * src.scale + dst.bias;
        return dst[0] + dst[src.n - 1];
      }
      const dst = new Array(4096).fill(0);
      dst.bias = 7;
      const src = { n: 4000, scale: 3 };
      let answer = 0;
      for (let call = 0; call < 100; call++) answer += fill(src, dst);
      print(answer);
    "#;

/// The index of the function named `name` in `program`.

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_reads_fields_in_a_loop_that_stores_elements() {
    // The loop reads `src.n`, `src.scale` and a named property of the very array it stores
    // into: in-bounds element stores leave every named property as it was.
    let source = SHARED_OSR_READS_FIELDS_IN_A_LOOP_THAT_STORES_ELEMENTS_SOURCE;
    let program = Engine::specialize(source, "osr-field-store.js").unwrap();
    let function_id = function_named(&program, "fill");
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            ["1201100"],
            "{policy:?}"
        );
        assert_field_store_loop_tiers(&compiled, function_id, policy);
    }
}

/// Checks the field-reading store loop of `function` is admitted and compiled as `policy` tiers it.
#[cfg(not(quench_profiled))]
fn assert_field_store_loop_tiers(vm: &Vm, function: usize, policy: quench_runtime::MemoryPolicy) {
    let osr = main_osr(vm, function);
    // Loop sites are analyzed only where the JavaScript tiers run (`PolicyTiers::js_function_tiers`).
    let analyzes = quench_runtime::vm::tier_policy::tier_may_run(policy, quench_runtime::jit_mode::Tier::ANY);
    assert_eq!(
        osr.admitted_sites,
        usize::from(analyzes),
        "field-reading store loop admission under {policy:?}"
    );
    let compiles = crate::compiled::loop_tier_compiles(policy);
    assert_eq!(
        osr.currently_compiled_sites,
        usize::from(compiles),
        "store loop native code under {policy:?}"
    );
}

/// The program source of `shared_osr_nested_array_reads_reload_receivers_and_preserve_effects`.
const SHARED_OSR_NESTED_ARRAY_READS_RELOAD_RECEIVERS_AND_PRESERVE_EFFECTS_SOURCE: &str = r#"
      function nestedGrow(rows, target, count, key) {
        let sum = 0;
        for (let i = 1; i < count; i++) {
          let value = rows[i % 2][key];
          target[i] = (value + i) | 0;
          sum = (sum + target[i]) | 0;
        }
        return sum;
      }
      let checksum = 0;
      for (let call = 0; call < 12; call++) {
        const a = [call + 3];
        const rows = [a, [7]];
        checksum = (checksum + nestedGrow(rows, a, 3000, 0)) | 0;
        rows[1] = [19];
        checksum = (checksum + nestedGrow(rows, a, 3000, 0)) | 0;
      }
      print(checksum);
      let effects = 0;
      const key = { toString() { effects++; $262.gc(); return '0'; } };
      print(nestedGrow([[3], [7]], [0], 4, key));
      print(effects);
      const thrown = {};
      let same = false;
      effects = 0;
      const proto = Object.create(Array.prototype);
      Object.defineProperty(proto, '0', { get() { effects++; $262.gc(); throw thrown; } });
      const hole = [];
      Object.setPrototypeOf(hole, proto);
      try { nestedGrow([[3], hole], [0], 4, 0); } catch (error) { same = error === thrown; }
      print(effects);
      print(same);
      effects = 0;
      const accessor = [];
      Object.defineProperty(accessor, '0', { get() { effects++; $262.gc(); return 11; } });
      print(nestedGrow([[3], accessor], [0], 4, 0));
      print(effects);
      for (const key of [-1, 0.5, -0, 2147483647])
        print(nestedGrow([[3], [7]], [0], 4, key));
      globalThis.nestedSeed = [3];
      globalThis.nestedRows = [nestedSeed, [7]];
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_nested_array_reads_reload_receivers_and_preserve_effects() {
    let source = SHARED_OSR_NESTED_ARRAY_READS_RELOAD_RECEIVERS_AND_PRESERVE_EFFECTS_SOURCE;
    let program = Engine::specialize(source, "osr-nested-array-read.js").unwrap();
    let function_id = function_named(&program, "nestedGrow");
    let expected = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(expected.clone()).with_test262());
    interpreter.execute(&program).unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(*output.borrow(), *expected.borrow());
    let native_runs = |vm: &Vm| {
        vm.programs
            .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
            .unwrap()
            .get(function_id)
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .unwrap()
            .osr_diagnostics()
            .native_region_runs
    };
    let before = native_runs(&vm);
    assert!(before > 0, "nested reads must execute in the native body");
    let diagnostics = vm
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .unwrap()
        .get(function_id)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .unwrap()
        .osr_diagnostics();
    assert!(
        diagnostics.native_region_runs > diagnostics.exits + 10,
        "nested probe must complete native bodies, not merely enter and exit: {diagnostics:?}"
    );
    assert_eq!(
        output.borrow().as_slice(),
        [
            "108737796",
            "23",
            "3",
            "1",
            "true",
            "31",
            "2",
            "0",
            "0",
            "23",
            "0"
        ]
    );
    vm.collect_now(&program);
    let function_atom = vm.intern_atom("nestedGrow");
    let function = vm.own_property(vm.realm.globals, function_atom).unwrap();
    let rows_atom = vm.intern_atom("nestedRows");
    let rows = vm.own_property(vm.realm.globals, rows_atom).unwrap();
    let seed_atom = vm.intern_atom("nestedSeed");
    let seed = vm.own_property(vm.realm.globals, seed_atom).unwrap();
    let epoch = vm.heap.collection_epoch();
    vm.heap.make_collection_due_after_growth_for_test();
    let result = vm
        .call_value(
            &program,
            function,
            Value::UNDEFINED,
            &[rows, seed, Value::integer(6000), Value::integer(0)],
        )
        .unwrap();
    let expected_sum: i32 = (1..6000).map(|i| i + if i % 2 == 1 { 7 } else { 3 }).sum();
    assert_eq!(result, Value::integer(expected_sum));
    assert!(native_runs(&vm) > before);
    assert!(
        vm.heap.collection_epoch() > epoch,
        "nested receivers survive rooted debt exit"
    );
}

/// The program source of `shared_osr_moves_tagged_array_values_before_effectful_calls`.
const SHARED_OSR_MOVES_TAGGED_ARRAY_VALUES_BEFORE_EFFECTFUL_CALLS_SOURCE: &str = r#"
      let calls = 0;
      function effect(array) {
        calls++;
        if (calls === 1001) array[0] = 100;
      }
      function run(array, callback) {
        for (let index = 0; index < 2000; index++) {
          const alias = array;
          callback(alias);
        }
        return array[0];
      }
      const values = [1, 1];
      let result = 0;
      for (let repeat = 0; repeat < 25; repeat++) result = run(values, effect);
      print(result + " " + calls);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_moves_tagged_array_values_before_effectful_calls() {
    // Copying the array into a callback argument is a tagged Move; its call is an exact-PC
    // boundary, so the callback may mutate the array before the next native entry reloads it.
    let source = SHARED_OSR_MOVES_TAGGED_ARRAY_VALUES_BEFORE_EFFECTFUL_CALLS_SOURCE;
    let program = Engine::specialize(source, "osr-tagged-array-move-call-boundary.js").unwrap();
    let function_id = function_named(&program, "run");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
    compiled.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );
    assert_eq!(compiled_output.borrow().as_slice(), ["100 50000"]);

    let view = compiled
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .unwrap()
        .get(function_id)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("hot tagged-Move callback loop lane view");
    let osr = view.osr_diagnostics();
    assert_eq!(
        osr.sites.len(),
        1,
        "one loop must have one OSR site: {osr:?}"
    );
    let site = &osr.sites[0];
    assert!(
        site.admitted && site.deferred_call,
        "the call is a resumable exact-PC boundary: {site:?}"
    );
    assert!(
        site.compile_attempts > 0 && site.native_region_runs > 0 && site.exits == 0,
        "tagged Move and its call run natively, the call as a step in place: {site:?}"
    );
    assert_eq!(
        site.call_boundary_pcs.len(),
        1,
        "one dynamic callback site: {site:?}"
    );
}

/// The program source of `shared_osr_reads_tagged_dense_values_and_falls_back_on_array_holes`.
const SHARED_OSR_READS_TAGGED_DENSE_VALUES_AND_FALLS_BACK_ON_ARRAY_HOLES_SOURCE: &str = r#"
      let calls = 0;
      let sawHole = false;
      const values = [{ kind: "present" }];
      function effect(value) {
        calls++;
        if (calls === 1001) delete values[0];
        if (value === undefined) sawHole = true;
      }
      function run(array, callback) {
        for (let index = 0; index < 2000; index++) {
          const value = array[0];
          callback(value);
        }
      }
      for (let repeat = 0; repeat < 25; repeat++) run(values, effect);
      print(sawHole + " " + calls);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_reads_tagged_dense_values_and_falls_back_on_array_holes() {
    // A dense indexed read may produce any JS value. Native code can carry that boxed word
    // through a Move; a hole's prototype lookup is the interpreter's GetIndex step, made in place.
    let source = SHARED_OSR_READS_TAGGED_DENSE_VALUES_AND_FALLS_BACK_ON_ARRAY_HOLES_SOURCE;
    let program =
        Engine::specialize(source, "osr-tagged-array-read-hole-call-boundary.js").unwrap();
    let function_id = function_named(&program, "run");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
    compiled.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );
    assert_eq!(compiled_output.borrow().as_slice(), ["true 50000"]);

    let view = compiled
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .unwrap()
        .get(function_id)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("hot tagged-index callback loop lane view");
    let osr = view.osr_diagnostics();
    assert_eq!(
        osr.sites.len(),
        1,
        "one loop must have one OSR site: {osr:?}"
    );
    let site = &osr.sites[0];
    assert!(
        site.admitted && site.deferred_call,
        "the callback remains an exact-PC boundary: {site:?}"
    );
    assert!(
        site.compile_attempts > 0 && site.native_region_runs > 0,
        "tagged indexed reads should execute natively: {site:?}"
    );
    assert_eq!(
        site.exits, 0,
        "the dynamic call and a hole's prototype lookup are steps in place, not leaves: {site:?}"
    );
    assert_eq!(
        site.call_boundary_pcs.len(),
        1,
        "one dynamic callback site: {site:?}"
    );
}

const REPLACED_ARRAY_RECEIVERS_SOURCE: &str = r#"
          function fill(rows, column) {
            for (let row = 0; row < 4; row++) rows[row][column] = column * 4 + row;
          }
          function sumRows(rows, column) {
            let sum = 0;
            for (let row = 0; row < 4; row++) sum += rows[row][column];
            return sum;
          }
          const rows = [[], [], [], []];
          for (let call = 0; call < 500; call++) fill(rows, call);
          let errors = 0;
          for (let row = 0; row < 4; row++) {
            for (let column = 0; column < 500; column++) {
              if (rows[row][column] !== column * 4 + row) errors++;
            }
          }
          print(errors);
          let total = 0;
          for (let column = 0; column < 500; column++) total += sumRows(rows, column);
          print(total);
          print(rows.map(row => row.length).join(','));
          let stores = 0;
          const thrown = {};
          const proxy = new Proxy([], { set() { stores++; throw thrown; } });
          let same = false;
          try { fill([[], proxy, [], []], 0); } catch (error) { same = error === thrown; }
          print(stores);
          print(same);
        "#;

#[cfg(not(quench_profiled))]
fn replaced_array_receivers_program() -> quench_runtime::ResidualProgram {
    Engine::compile(quench_runtime::ExecutionRequest::script(
        REPLACED_ARRAY_RECEIVERS_SOURCE,
        "osr-nested-array-receiver.js",
    ))
    .unwrap()
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_guards_replaced_nested_array_receivers() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = replaced_array_receivers_program();
    let function_ids: Vec<_> = ["fill", "sumRows"]
        .into_iter()
        .map(|expected| {
            program
                .functions
                .iter()
                .position(|function| {
                    function
                        .header()
                        .name
                        .is_some_and(|name| &program.atoms[name as usize] == expected)
                })
                .unwrap()
        })
        .collect();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(mode);
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["0", "1999000", "500,500,500,500", "1", "true"]
        );
        if mode == quench_runtime::ExecutionMode::Compiled {
            let views = vm
                .programs
                .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
                .unwrap();
            for &function_id in &function_ids {
                let view = views
                    .get(function_id)
                    .and_then(quench_runtime::vm::program_store::derived_lane_view)
                    .unwrap();
                let diagnostics = view.osr_diagnostics();
                assert!(diagnostics.native_region_runs > 0, "{diagnostics:?}");
            }
        }
    }
}
