//! VM regressions: osr field receivers.

use super::*;

/// The program source of `shared_osr_compiles_a_guarded_numeric_field_loop`.
const SHARED_OSR_COMPILES_A_GUARDED_NUMERIC_FIELD_LOOP_SOURCE: &str = r#"
      function sum(item) {
        let total = 0;
        for (let index = 0; index < item.limit; index++) total += index;
        return total;
      }
      const item = { limit: 10000 };
      let answer = 0;
      for (let call = 0; call < 100; call++) answer += sum(item);
      print(answer);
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
fn shared_osr_compiles_a_guarded_numeric_field_loop() {
    let source = SHARED_OSR_COMPILES_A_GUARDED_NUMERIC_FIELD_LOOP_SOURCE;
    let program = Engine::specialize(source, "osr-numeric-field.js").unwrap();
    let function_id = function_index_named(&program, "sum");

    // Each policy compiles the loop at its own optimization level, or not at all
    // (`PolicyTiers::loop_tier`); the result is the same either way.
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();

        assert_eq!(
            compiled_output.borrow().as_slice(),
            ["4999500000"],
            "{policy:?}"
        );
        let osr = main_osr(&compiled, function_id);
        // Loop sites are analyzed only where the JavaScript tiers run (`PolicyTiers::js_function_tiers`).
        let analyzes = crate::vm::tier_policy::tier_may_run(policy, crate::jit_mode::Tier::ANY);
        assert_eq!(
            osr.admitted_sites,
            usize::from(analyzes),
            "field loop admission under {policy:?}"
        );
        let compiles = super::super::compiled::loop_tier_compiles(policy);
        assert_eq!(
            osr.currently_compiled_sites,
            usize::from(compiles),
            "field loop native code under {policy:?}"
        );
    }
}

#[test]
fn shared_osr_reads_fields_of_receivers_the_loop_loads() {
    // A receiver an indexed read loads, moved into its variable, is a tagged value whose
    // field reads load natively: inline storage (two fields, negative integers), an object
    // whose double moves its values out of inline storage and one of another shape leave
    // for the lane; results match Node.
    let source = r#"
function run(list, n) {
  var s = 0;
  for (var k = 0; k < n; k++) { var o = list[k & 7]; s = (s + o.a * 3 + o.b) | 0; }
  return s;
}
var out = [];
for (var r = 0; r < 300; r++) {
  var list = [];
  for (var j = 0; j < 8; j++) list.push({ a: j - 3 + r, b: (j * 7) | 0 });
  if (r == 200) list[3].a = 1.5;
  if (r == 250) list[5] = { a: 2, b: 3, c: 4 };
  if (r == 260) list[1].b = -1000000;
  out.push(run(list, 500));
}
print(out.slice(-3).join(",") + " " + out[100] + " " + out[200] + " " + out[250] + " " + out[260]);
    "#;
    let expected = ["458420,459920,461420 162920 275372 339436 -62597521"];
    let program = Engine::specialize(source, "osr-loaded-receivers.js").unwrap();
    for mode in [None, Some(crate::ExecutionMode::Compiled)] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if let Some(mode) = mode {
            vm.set_execution_mode(mode);
        }
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode:?}");
    }
}

/// The program source of `shared_osr_drops_only_the_int32_guards_ranges_and_reads_cover`.
const SHARED_OSR_DROPS_ONLY_THE_INT32_GUARDS_RANGES_AND_READS_COVER_SOURCE: &str = r#"
function mix(a, k, n) {
  var s = 0, inf = 0, big = 0;
  for (var i = 0; i < n; i++) {
    var l = a[i] & 0x3fff, h = a[i] >> 14;
    var m = k * l + h * (k & 0x3fff);
    s = (s + ((m & 0x3fff) << 14) + (m >> 14)) | 0;
    var p = k * l;
    if (1 / p < 0 && p == 0) inf++;
    big = big + a[i] * 65536;
  }
  return s + " " + inf + " " + big;
}
var a = [];
for (var i = 0; i < 300; i++) a.push(i % 7 == 0 ? 0 : (i * 2654435761) & 0x7fffffff);
var out = "";
for (var c = 0; c < 300; c++) out = mix(a, c % 2 ? -5 : 3, 300);
print(out);
"#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_drops_only_the_int32_guards_ranges_and_reads_cover() {
    // `m`'s products and sums stay in range and are read only by sums and bitwise
    // operators; `p` is read by a division, which tells -0 from +0, and `big` overflows.
    let source = SHARED_OSR_DROPS_ONLY_THE_INT32_GUARDS_RANGES_AND_READS_COVER_SOURCE;
    let program = Engine::specialize(source, "osr-int32-facts.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(
        interpreted_output.borrow().as_slice(),
        ["-15100555 43 18079553300791296"]
    );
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

const FIELD_RECEIVERS_EXIT_SOURCE: &str = r#"
          function sumList(node) {
            let total = 0;
            while (node !== null) {
              total += node.value;
              node = node.next;
            }
            return total;
          }
          let head = null;
          for (let value = 32; value > 0; value--) head = { pad: 0, marker: 0, value, next: head };
          globalThis.osrFieldHead = head;
          let repeated = 0;
          for (let call = 0; call < 300; call++) repeated += sumList(head);
          print(repeated);

          let getterCount = 0;
          const getterNode = { pad: 0, marker: 0, next: null };
          Object.defineProperty(getterNode, 'value', {
            get() { getterCount++; return 7; }, enumerable: true
          });
          print(sumList({ pad: 0, marker: 0, value: 1, next: getterNode }));
          print(getterCount);

          let proxyGets = 0;
          const proxyNode = new Proxy({ pad: 0, marker: 0, value: 9, next: null }, {
            get(target, key, receiver) {
              if (key === 'value' || key === 'next') proxyGets++;
              return Reflect.get(target, key, receiver);
            }
          });
          print(sumList({ pad: 0, marker: 0, value: 1, next: proxyNode }));
          print(proxyGets);

          const thrown = Error('field getter');
          let throwCount = 0;
          const throwingNode = { pad: 0, marker: 0, next: null };
          Object.defineProperty(throwingNode, 'value', {
            get() { throwCount++; throw thrown; }, enumerable: true
          });
          let sameError = false;
          try { sumList({ pad: 0, marker: 0, value: 1, next: throwingNode }); }
          catch (error) { sameError = error === thrown; }
          print(throwCount);
          print(sameError);
        "#;

#[cfg(not(quench_profiled))]
fn field_receivers_exit_program() -> crate::ResidualProgram {
    Engine::compile(crate::ExecutionRequest::script(
        FIELD_RECEIVERS_EXIT_SOURCE,
        "osr-changing-field-receiver.js",
    ))
    .unwrap();
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_reloads_changing_field_receivers_and_exits_before_effects() {
    crate::vm::tier_policy::force_admission();
    let program = field_receivers_exit_program();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "sumList")
        })
        .expect("changing receiver loop function");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.execute(&program).unwrap();
    assert_eq!(
        interpreted_output.borrow().as_slice(),
        ["158400", "8", "1", "10", "2", "1", "true"]
    );

    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );

    // A compiled raw field load embeds a shape ID. Compaction must retire it at
    // the mutation, before another loop admission can use the old descriptor.
    let native_runs_before_collection = {
        let views = vm
            .programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .expect("main program lane views");
        let view = views
            .get(function_id)
            .and_then(super::super::program_store::derived_lane_view)
            .expect("hot changing receiver lane view");
        view.osr_diagnostics().native_region_runs
    };
    let shape_count_before_churn = vm.shapes.len();
    for index in 0..shape_count_before_churn * 2 {
        let atom = vm.intern_atom(&format!("dead-osr-field-{index}"));
        vm.transition_shape(0, atom);
    }
    let shape_count_before_collection = vm.shapes.len();
    let epoch_before_collection = crate::heap::prototype_layout_epoch();
    vm.collect_now(&program);
    assert!(crate::heap::prototype_layout_epoch() > epoch_before_collection);
    assert!(
        vm.shapes.len() < shape_count_before_collection,
        "collection did not compact the test shapes"
    );
    let views = vm
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap();
    let view = views
        .get(function_id)
        .and_then(super::super::program_store::derived_lane_view)
        .unwrap();
    assert_eq!(
        view.osr_diagnostics().currently_compiled_sites,
        0,
        "compaction must retire dependent code immediately, without a backedge poll"
    );

    let sum_list_atom = vm.intern_atom("sumList");
    let sum_list = vm
        .own_property(vm.realm.globals, sum_list_atom)
        .expect("global sumList function");
    let head_atom = vm.intern_atom("osrFieldHead");
    let head = vm
        .own_property(vm.realm.globals, head_atom)
        .expect("rooted linked-list head");
    assert_eq!(
        vm.call_value(&program, sum_list, Value::UNDEFINED, &[head])
            .unwrap(),
        Value::number(528.0)
    );

    let diagnostics = main_osr(&vm, function_id);
    assert_eq!(
        diagnostics.currently_compiled_sites, 1,
        "OSR diagnostics: {diagnostics:?}"
    );
    assert!(
        diagnostics.compile_successes >= 2,
        "shape compaction did not recompile its stale field region: {diagnostics:?}"
    );
    assert!(
        diagnostics.native_region_runs > native_runs_before_collection,
        "changing receiver loop never entered native code: {diagnostics:?}"
    );
    assert_eq!(
        vm.programs.js_jit_field_cache_probes(
            super::super::program_store::ProgramId::MAIN,
            function_id as u32
        ),
        Some(0),
        "the out-of-line changing-receiver loads still called the field probe"
    );
}

const FIELD_RECEIVERS_NATIVE_SOURCE: &str = r#"
          function sumList(node) {
            let total = 0;
            while (node !== null) {
              total += node.value;
              node = node.next;
            }
            return total;
          }
          let head = null;
          for (let value = 32; value > 0; value--) head = { value, next: head };
          let repeated = 0;
          for (let call = 0; call < 300; call++) repeated += sumList(head);
          print(repeated);
          // One logical shape can have packed, arena and prototype-extras storage.
          head.value = 0.5;
          print(sumList(head));
          head.value = -0;
          print(1 / head.value);
          const derived = Object.create(head.next);
          print(sumList(head));
          print(Object.getPrototypeOf(derived) === head.next);

          let getterCount = 0;
          const getterNode = { next: null };
          Object.defineProperty(getterNode, 'value', {
            get() { getterCount++; return 7; }, enumerable: true
          });
          print(sumList({ value: 1, next: getterNode }));
          print(getterCount);

          let proxyGets = 0;
          const proxyNode = new Proxy({ value: 9, next: null }, {
            get(target, key, receiver) {
              if (key === 'value' || key === 'next') proxyGets++;
              return Reflect.get(target, key, receiver);
            }
          });
          print(sumList({ value: 1, next: proxyNode }));
          print(proxyGets);

          const thrown = Error('field getter');
          let throwCount = 0;
          const throwingNode = { next: null };
          Object.defineProperty(throwingNode, 'value', {
            get() { throwCount++; throw thrown; }, enumerable: true
          });
          let sameError = false;
          try { sumList({ value: 1, next: throwingNode }); }
          catch (error) { sameError = error === thrown; }
          print(throwCount);
          print(sameError);
        "#;

#[cfg(not(quench_profiled))]
fn field_receivers_native_program() -> crate::ResidualProgram {
    Engine::compile(crate::ExecutionRequest::script(
        FIELD_RECEIVERS_NATIVE_SOURCE,
        "osr-changing-field-receiver.js",
    ))
    .unwrap();
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_reloads_changing_field_receivers_and_enters_native() {
    crate::vm::tier_policy::force_admission();
    let program = field_receivers_native_program();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "sumList")
        })
        .expect("changing receiver loop function");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.execute(&program).unwrap();
    assert_eq!(
        interpreted_output.borrow().as_slice(),
        [
            "158400",
            "527.5",
            "-Infinity",
            "527",
            "true",
            "8",
            "1",
            "10",
            "2",
            "1",
            "true"
        ]
    );

    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );

    let diagnostics = main_osr(&vm, function_id);
    assert_eq!(
        diagnostics.currently_compiled_sites, 1,
        "OSR diagnostics: {diagnostics:?}"
    );
    assert!(
        diagnostics.native_region_runs > 0,
        "changing receiver loop never entered native code: {diagnostics:?}"
    );
}
