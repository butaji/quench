//! VM regressions: osr loop state.

use super::*;
use crate::core_tests::vm::tests::function_named;

#[test]
fn shared_osr_inner_loops_park_outer_registers_through_exits() {
    // The inner loop names none of `p`, `q`, `t`, `u` and parks them (`Parking`); its exit and a
    // guard leaving inside it (a double, then a string element) give them back. Results match Node.
    let source = r#"
function run(a, n) {
  var s = 0, p = 1, q = 2, t = 3, u = 4;
  for (var i = 0; i < n; i++) {
    p = (p * 3 + i) | 0; q = (q + p) | 0; t = (t ^ q) | 0; u = (u + t * 2) | 0;
    var c = 0;
    for (var j = 0; j < a.length; j++) { c = (c + a[j] * j) | 0; }
    s = (s + c + p + q + t + u) | 0;
  }
  return s + "," + p + "," + q + "," + t + "," + u;
}
var out = [];
for (var k = 0; k < 300; k++) {
  var a = []; for (var j = 0; j < 20; j++) a.push((j * 5 + k) | 0);
  if (k == 250) a[7] = 1.5;
  if (k == 270) a[9] = "x";
  out.push(run(a, 15));
}
print(out.slice(-3).join(";") + " " + out[100] + " " + out[250] + " " + out[270]);
    "#;
    let expected = [concat!(
        "215270622,17936126,26904137,20245649,70677662;215273472,17936126,26904137,20245649,70677662;",
        "215276322,17936126,26904137,20245649,70677662 214709172,17936126,26904137,20245649,70677662 ",
        "215106897,17936126,26904137,20245649,70677662 214990047,17936126,26904137,20245649,70677662"
    )];
    let program = Engine::specialize(source, "osr-parking.js").unwrap();
    for mode in [None, Some(quench_runtime::ExecutionMode::Compiled)] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if let Some(mode) = mode {
            vm.set_execution_mode(mode);
        }
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode:?}");
    }
}

/// The program source of `shared_osr_reads_initialized_captured_environment_locals_and_deopts_non_numbers`.
const ENVIRONMENT_LOCAL_BOUNDARY_SOURCE: &str = r#"
          function run(initial) {
            let captured = initial;
            function readCaptured() { return captured; }
            let index = 0;
            let total = 0;
            while (index < 100) {
              total += index;
              total += captured;
              index++;
            }
            return total + readCaptured();
          }
          let total = 0;
          for (let invocation = 0; invocation < 50; invocation++) total += run(2);
          print(total);
          print(run("x"));
        "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_reads_initialized_captured_environment_locals_and_deopts_non_numbers() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        ENVIRONMENT_LOCAL_BOUNDARY_SOURCE,
        "osr-environment-local-boundary.js",
    ))
    .unwrap();
    let function_id = function_named(&program, "run");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    let expected = interpreted_output.borrow().clone();
    assert_eq!(expected.len(), 2);
    assert_eq!(expected[0], "257600");

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.program_state.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(compiled_output.borrow().as_slice(), expected.as_slice());
    assert_environment_local_boundary(&compiled, function_id);
}

/// Asserts that the environment-local loop compiled, ran natively, and exited at the load of
/// the non-Number local.
#[cfg(not(quench_profiled))]
fn assert_environment_local_boundary(vm: &Vm, function_id: usize) {
    let diagnostics = main_osr(vm, function_id);
    assert!(
        diagnostics.compile_successes > 0,
        "environment-local boundary was not compiled: {diagnostics:?}"
    );
    assert!(
        diagnostics.native_region_runs > 0,
        "environment-local boundary never ran natively: {diagnostics:?}"
    );
    assert!(
        diagnostics.exits > 0,
        "a non-Number local did not fall back at its load: {diagnostics:?}"
    );
}

/// Creates dead shape IDs in bulk, then collects, so the shape table compacts.
fn compact_dead_shapes(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let shapes = vm.shape_state.shapes.len();
    for index in 0..shapes * 2 {
        let atom = vm.intern_atom(&format!("dead-reactive-shape-{index}"));
        vm.transition_shape(0, atom);
    }
    let shapes_before_collection = vm.shape_state.shapes.len();
    vm.collect_now(program);
    assert!(vm.shape_state.shapes.len() < shapes_before_collection);
}

/// The program source of `shared_osr_shape_invalidation_retires_only_dependent_code`.
const SHAPE_INVALIDATION_SOURCE: &str = r#"
        function sum(node) {
            let result = 0;
            while (node !== null) { result += node.value; node = node.next; }
            return result;
        }
        function scalar(n) {
            let result = 0;
            for (let i = 0; i < n; i++) result += i;
            return result;
        }
        function mutatePrototype() {
            Object.defineProperty(Object.prototype, 'unrelatedNativeField', { value: 1 });
        }
        let head = null;
        for (let value = 32; value > 0; value--) head = { pad: 0, marker: 0, value, next: head };
        globalThis.nativeOwnHead = head;
        for (let i = 0; i < 300; i++) if (sum(head) !== 528) throw 'sum';
        if (scalar(3000) !== 4498500) throw 'scalar';
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_shape_invalidation_retires_only_dependent_code() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = Engine::specialize(SHAPE_INVALIDATION_SOURCE, "osr-reactive-shapes.js").unwrap();
    let sum_id = program.function_named("sum").unwrap();
    let scalar_id = program.function_named("scalar").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.program_state.programs.disable_js_entry_specializations();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.program_state.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    let before = main_osr(&vm, sum_id);
    assert_eq!(before.currently_compiled_sites, 1);
    assert_eq!(main_osr(&vm, scalar_id).currently_compiled_sites, 1);

    // A watched prototype's layout change retires its own chain cells and all code holding
    // prototype values, not the global epoch.
    call_sum_after_prototype_change(&mut vm, &program);
    assert_eq!(
        main_osr(&vm, sum_id).compile_successes,
        before.compile_successes,
        "an unrelated prototype change does not invalidate own-field shape/slot facts"
    );

    compact_dead_shapes(&mut vm, &program);
    assert_eq!(
        main_osr(&vm, sum_id).currently_compiled_sites,
        0,
        "shape-dependent code is retired by compaction before its next entry"
    );
    assert_eq!(
        main_osr(&vm, scalar_id).currently_compiled_sites,
        1,
        "scalar code has no shape-ID dependency"
    );
}

/// Mutates the watched prototype, then calls `sum` on the rooted list, which must sum to 528.
#[cfg(not(quench_profiled))]
fn call_sum_after_prototype_change(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let mutate_atom = vm.intern_atom("mutatePrototype");
    let mutate = vm.own_property(vm.core.realm.globals, mutate_atom).unwrap();
    vm.call_value(program, mutate, Value::UNDEFINED, &[])
        .unwrap();
    let sum_atom = vm.intern_atom("sum");
    let sum = vm.own_property(vm.core.realm.globals, sum_atom).unwrap();
    let head_atom = vm.intern_atom("nativeOwnHead");
    let head = vm.own_property(vm.core.realm.globals, head_atom).unwrap();
    assert_eq!(
        vm.call_value(program, sum, Value::UNDEFINED, &[head])
            .unwrap(),
        Value::number(528.0)
    );
}
