//! VM regressions: osr equality branches.

use super::*;

#[cfg(not(quench_profiled))]
fn strict_inequality_program() -> crate::ResidualProgram {
    Engine::compile(crate::ExecutionRequest::script(
        r#"
          function count(value) {
            let index = 0;
            let total = 0;
            while (index < 4) {
              if (value !== null) total++;
              index++;
            }
            return total;
          }
          let nullTotal = 0;
          let undefinedTotal = 0;
          let objectTotal = 0;
          for (let call = 0; call < 300; call++) {
            nullTotal += count(null);
            undefinedTotal += count();
            objectTotal += count({});
          }
          print(nullTotal);
          print(undefinedTotal);
          print(objectTotal);
        "#,
        "osr-strict-inequality-nullish.js",
    ))
    .unwrap();
}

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
fn shared_osr_compiles_strict_inequality_branches_for_null_and_undefined() {
    crate::vm::tier_policy::force_admission();
    let program = strict_inequality_program();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "count")
        })
        .expect("strict inequality loop function");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(
        interpreted_output.borrow().as_slice(),
        ["0", "1200", "1200"]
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
    assert!(
        diagnostics.compile_successes > 0,
        "strict inequality loop did not compile: {diagnostics:?}"
    );
    assert!(
        diagnostics.native_region_runs > 0,
        "strict inequality loop did not run natively: {diagnostics:?}"
    );
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_compiles_typeof_switch_indices_and_falls_back_for_heap_values() {
    crate::vm::tier_policy::force_admission();
    let program = typeof_switch_program();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "classify")
        })
        .expect("typeof switch function");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.execute(&program).unwrap();

    assert_eq!(
        interpreted_output.borrow().as_slice(),
        ["3200", "16", "32", "0", "16", "8", "8", "24", "8", "8", "8"],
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
        "OSR diagnostics: {diagnostics:?}"
    );
    assert_eq!(
        diagnostics.exits, 16,
        "only the two eight-iteration heap cases should leave at typeof: {diagnostics:?}",
    );
}

fn typeof_switch_program() -> crate::ResidualProgram {
    let program = Engine::compile(crate::ExecutionRequest::script(
        r#"
          function classify(value) {
            let total = 0;
            let iteration = 0;
            while (iteration < 8) {
              switch (typeof value) {
                case 'number': total += 1; break;
                case 'object': total += 2; break;
                case 'boolean': total += 3; break;
                case 'undefined': total += 4; break;
              }
              iteration++;
            }
            return total;
          }
          let total = 0;
          for (let call = 0; call < 200; call++) total += classify(call % 2 ? 17 : false);
          print(total);
          print(classify(null));
          print(classify(undefined));
          print(classify('heap string'));
          print(classify({}));
          print(classify(NaN));
          print(classify(-0));
          print(classify(true));
          print(classify(1.25));
          print(classify(Infinity));
          print(classify(-Infinity));
        "#,
        "osr-typeof-switch-index.js",
    ))
    .unwrap();
    program
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_tagged_number_equality_keeps_boolean_negation_and_number_semantics() {
    crate::vm::tier_policy::force_admission();
    let program = tagged_number_equality_program();
    let function_id = function_index_named(&program, "classify");
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(
        interpreted.borrow().as_slice(),
        ["8", "8", "16", "16", "16", "16", "16", "816", "16", "16"]
    );

    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.programs.disable_js_entry_specializations();
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
    let diagnostics = main_osr(&vm, function_id);
    assert_eq!(diagnostics.currently_compiled_sites, 1, "{diagnostics:?}");
    assert!(diagnostics.native_region_runs > 0, "{diagnostics:?}");
    assert_eq!(
        diagnostics.exits, 0,
        "strict comparisons must not coerce or exit: {diagnostics:?}"
    );
}

fn tagged_number_equality_program() -> crate::ResidualProgram {
    let program = Engine::compile(crate::ExecutionRequest::script(
        r#"
          function classify(value) {
            let total = 0;
            let iteration = 0;
            while (iteration < 8) {
              if (value === null) total += 100;
              if (value === 0) total += 1;
              if (value !== 0) total += 2;
              iteration++;
            }
            return total;
          }
          for (let call = 0; call < 200; call++) classify(call % 2);
          print(classify(0));
          print(classify(-0));
          print(classify(NaN));
          print(classify(1.25));
          print(classify(Infinity));
          print(classify(false));
          print(classify(undefined));
          print(classify(null));
          print(classify('0'));
          print(classify({ valueOf() { throw 'must not coerce'; } }));
        "#,
        "osr-tagged-number-equality.js",
    ))
    .unwrap();
    program
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_compiles_loose_nullish_equality_without_coercion() {
    crate::vm::tier_policy::force_admission();
    let program = Engine::compile(crate::ExecutionRequest::script(
        r#"
          function seed() { return 0; }
          function countNonNull(value) {
            let count = seed();
            let hits = 0;
            while (count < 4) {
              if (value != null) hits++;
              count++;
            }
            return hits;
          }
          let coercions = 0;
          const object = { valueOf() { coercions++; throw Error('nullish equality coerced'); } };
          let result = 0;
          for (let call = 0; call < 400; call++) {
            result += countNonNull(call % 2 ? object : undefined);
          }
          if (coercions !== 0) throw Error('nullish equality coerced an object');
          print(result);
          print(countNonNull(null));
          print(countNonNull({}));
        "#,
        "osr-loose-nullish-equality.js",
    ))
    .unwrap();
    let _disassembly = program.disassemble();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "countNonNull")
        })
        .expect("loose nullish loop function");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.execute(&program).unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["800", "0", "4"]);

    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["800", "0", "4"]);

    let diagnostics = main_osr(&vm, function_id);
    assert_eq!(
        diagnostics.currently_compiled_sites, 1,
        "OSR diagnostics: {diagnostics:?}"
    );
    assert!(
        diagnostics.native_region_runs > 0,
        "native OSR region never ran; diagnostics: {diagnostics:?}"
    );
}
