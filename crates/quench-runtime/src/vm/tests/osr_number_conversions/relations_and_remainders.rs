//! OSR number conversion tests: relations and remainders.

use super::*;

/// The program source of `shared_osr_remainder_preserves_number_edges_and_coercion`.
const SHARED_OSR_REMAINDER_PRESERVES_NUMBER_EDGES_AND_COERCION_SOURCE: &str = r#"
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
fn shared_osr_remainder_preserves_number_edges_and_coercion() {
    let source = SHARED_OSR_REMAINDER_PRESERVES_NUMBER_EDGES_AND_COERCION_SOURCE;
    let program = Engine::specialize(source, "osr-remainder-number-edges.js").unwrap();
    let function_id = function_index_named(&program, "remainderLoop");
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

/// The program source of `shared_osr_number_comparison_results_are_booleans`.
const SHARED_OSR_NUMBER_COMPARISON_RESULTS_ARE_BOOLEANS_SOURCE: &str = r#"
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

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_number_comparison_results_are_booleans() {
    let source = SHARED_OSR_NUMBER_COMPARISON_RESULTS_ARE_BOOLEANS_SOURCE;
    let program = Engine::specialize(source, "osr-number-comparison-results.js").unwrap();
    let function_id = function_index_named(&program, "compareLoop");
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
            assert_comparison_region_ran_natively(&vm, function_id);
        }
    }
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
    let function_id = function_index_named(&program, "countNegative");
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
    let function_id = function_index_named(&program, "negate");
    assert_unary_loop_compiled(&vm, function_id);
}

/// Requires that the `negate` loop was admitted to OSR and compiled natively.
fn assert_unary_loop_compiled(vm: &Vm, function_id: usize) {
    let osr = main_osr(vm, function_id);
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

/// Requires that the comparison function `function_id` ran a native region in `vm`.
fn assert_comparison_region_ran_natively(vm: &Vm, function_id: usize) {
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
