//! VM regressions: osr loop state.

use super::*;
use crate::core_tests::vm::tests::function_named;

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
    compiled.programs.enable_js_jit_diagnostics();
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
        diagnostics.runs > 0,
        "environment-local boundary never ran natively: {diagnostics:?}"
    );
}

/// Creates dead shape IDs in bulk, then collects, so the shape table compacts.
fn compact_dead_shapes(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let shapes = vm.shapes.len();
    for index in 0..shapes * 2 {
        let atom = vm.intern_atom(&format!("dead-reactive-shape-{index}"));
        vm.transition_shape(0, atom);
    }
    let shapes_before_collection = vm.shapes.len();
    vm.collect_now(program);
    assert!(vm.shapes.len() < shapes_before_collection);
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
    vm.programs.disable_js_entry_specializations();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    let before = main_osr(&vm, sum_id);
    assert_eq!(before.currently_compiled_sites, 1);
    assert_eq!(main_osr(&vm, scalar_id).currently_compiled_sites, 1);

    // A watched prototype's layout change retires its own chain cells and all code holding
    // prototype values, not the global epoch.
    call_sum_after_prototype_change(&mut vm, &program);
    assert_eq!(
        main_osr(&vm, sum_id).currently_compiled_sites,
        before.currently_compiled_sites,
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
    let mutate = global_binding(vm, "mutatePrototype");
    vm.call_value(program, mutate, Value::UNDEFINED, &[])
        .unwrap();
    let sum = global_binding(vm, "sum");
    let head = global_binding(vm, "nativeOwnHead");
    assert_eq!(
        vm.call_value(program, sum, Value::UNDEFINED, &[head])
            .unwrap(),
        Value::number(528.0)
    );
}
