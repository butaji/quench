//! VM regressions: osr branch truthiness.

use super::*;

const NUMERIC_MASK_BRANCH_SOURCE: &str = r#"
      function maskedScan(values, mask) {
        let sum = 0;
        const length = values.length;
        for (let i = 0; i < length; i++) if (values[i] & mask) sum++;
        return sum;
      }
      function nestedSelect(rows, values, output, count) {
        let sum = 0;
        for (let i = count; i; i--) {
          let value = values[i & 3 ? i : i - 4];
          let result = i <= 4 || count - i < 4 ? value
            : rows[0][value & 3] ^ rows[1][(value >>> 2) & 3];
          output[count - i] = result;
          sum = (sum + result) | 0;
        }
        return sum;
      }
      const values = [];
      for (let i = 0; i < 64; i++) values.push(i);
      let checksum = 0;
      for (let call = 0; call < 100; call++) {
        checksum += maskedScan(values, 3);
        checksum += nestedSelect([[1,3,5,7], [11,13,17,19]], values, [], 64);
      }
      print(checksum);
      print(maskedScan([-0, NaN, Infinity, -Infinity, 0.5, -1.5, 2147483647,
        2147483648, 4294967295, 4294967296, 1e30, -1e30], 3));
      let order = '';
      const left = { valueOf() { order += 'L'; $262.gc(); return 7; } };
      const right = { valueOf() { order += 'R'; $262.gc(); return 3; } };
      print(maskedScan([left, left], right));
      print(order);
      const thrown = {};
      let same = false;
      try { maskedScan([left], { valueOf() { order += 'X'; throw thrown; } }); }
      catch (error) { same = error === thrown; }
      print(same);
      print(order);
      print(maskedScan([0n, 1n, 2n], 1n));
      let mixed = false;
      try { maskedScan([1n], 1); } catch (error) { mixed = error instanceof TypeError; }
      print(mixed);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_numeric_mask_branches_preserve_conversion_and_nested_reads() {
    quench_runtime::vm::tier_policy::force_admission();
    let source = NUMERIC_MASK_BRANCH_SOURCE;
    let program = Engine::specialize(source, "osr-numeric-mask-branch.js").unwrap();
    let expected = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(expected.clone()).with_test262());
    interpreter.execute(&program).unwrap();
    assert_eq!(
        expected.borrow().as_slice(),
        ["114000", "3", "2", "LRLR", "true", "LRLRLX", "1", "true"]
    );
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(*output.borrow(), *expected.borrow());
    for name in ["maskedScan", "nestedSelect"] {
        assert_named_region_runs_natively(&vm, &program, name);
    }
}

/// Requires that the function called `name` ran mostly native regions in `vm`.
fn assert_named_region_runs_natively(
    vm: &Vm,
    program: &quench_runtime::bytecode::ResidualProgram,
    name: &str,
) {
    let function_id = program.function_named(name).unwrap();
    let diagnostics = vm
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap()
        .get(function_id)
        .and_then(super::super::program_store::derived_lane_view)
        .unwrap()
        .osr_diagnostics();
    assert!(
        diagnostics.native_region_runs > diagnostics.exits + 10,
        "{name}: {diagnostics:?}"
    );
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_compiles_numeric_truthiness_branches() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = numeric_truthiness_program();
    let _disassembly = program.disassemble();
    let function_id = truthiness_loop_index(&program);
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.execute(&program).unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["1200", "2", "ok"]);

    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();

    assert_eq!(output.borrow().as_slice(), ["1200", "2", "ok"]);
    assert_truthiness_loop_compiled(&vm, function_id);
}

/// Finds the truthiness loop, requires its conditional jumps, and returns its function index.
fn truthiness_loop_index(program: &quench_runtime::ResidualProgram) -> usize {
    let function_id = function_index_named(program, "whileTruthy");
    let function = &program.functions[function_id];
    let contains = |op| {
        function
            .code
            .iter()
            .any(|instruction| instruction.as_wide().op() == op)
    };
    assert!(
        contains(quench_runtime::bytecode::Op::JumpFalse),
        "truthiness loop must contain JumpFalse"
    );
    assert!(
        contains(quench_runtime::bytecode::Op::JumpTrue),
        "truthiness loop must contain JumpTrue"
    );
    function_id
}

/// The index of the function named `name` in `program`.
fn function_index_named(program: &quench_runtime::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap_or_else(|| panic!("function {name} is not in the program"))
}

/// Requires that the truthiness loop kept its native code and, under JS JIT tracing, ran it.
fn assert_truthiness_loop_compiled(vm: &Vm, function_id: usize) {
    let diagnostics = main_osr(vm, function_id);
    assert_eq!(
        diagnostics.currently_compiled_sites, 1,
        "truthiness loop did not retain native code"
    );
    if quench_runtime::trace::Channel::JsJit.on() {
        assert!(
            diagnostics.compile_successes > 0,
            "loop OSR compilation did not succeed"
        );
        assert!(
            diagnostics.native_region_runs > 0,
            "loop OSR code never ran"
        );
    }
}

/// The numeric truthiness program: branches over numbers and other values.
fn numeric_truthiness_program() -> quench_runtime::ResidualProgram {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        r#"
          function zero() { return 0; }
          function whileTruthy(value) {
            let count = zero();
            while (value) {
              count++;
              if (!(value || 0)) value = 0;
              value--;
            }
            return count;
          }
          let total = 0;
          if (whileTruthy('x') !== 1) throw Error('non-number loop fallback');
          for (let call = 0; call < 300; call++) {
            total += whileTruthy(4);
          }
          print(total);
          if (whileTruthy(0) !== 0 || whileTruthy(-0) !== 0 || whileTruthy(NaN) !== 0) {
            throw Error('false numeric loop truthiness');
          }
          print(whileTruthy(2));
          print('ok');
        "#,
        "osr-numeric-truthiness.js",
    ))
    .unwrap();
    program
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_compiles_strict_null_identity_branches_on_rooted_values() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = strict_null_identity_program();
    let _disassembly = program.disassemble();
    let function_id = function_index_named(&program, "countNull");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.execute(&program).unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["3200", "2", "2"]);

    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["3200", "2", "2"]);
    assert_strict_null_loop_compiled(&vm, function_id);
}

/// The strict null identity program: a loop whose branches compare against `null` and rooted values.
fn strict_null_identity_program() -> quench_runtime::ResidualProgram {
    Engine::compile(quench_runtime::ExecutionRequest::script(
        r#"
          function seed() { return 0; }
          function countNull(value) {
            let count = seed();
            let hits = 0;
            let current = value;
            while (count < 4) {
              if (current === null) {
                hits++;
                current = value;
              } else {
                current = null;
              }
              count++;
            }
            return current === null ? hits + 10 : hits;
          }
          let result = 0;
          for (let call = 0; call < 400; call++) {
            result += countNull(call % 2 ? null : {});
          }
          print(result);
          print(countNull(undefined));
          print(countNull({}));
        "#,
        "osr-strict-null-identity.js",
    ))
    .unwrap()
}

/// Requires that the strict null loop kept its native code and, under JS JIT tracing, ran it.
fn assert_strict_null_loop_compiled(vm: &Vm, function_id: usize) {
    let diagnostics = main_osr(vm, function_id);
    assert_eq!(
        diagnostics.currently_compiled_sites,
        1,
        "OSR diagnostics: plain={}, admitted={}, attempts={}, successes={}, native={}, rejects={:?}",
        diagnostics.plain_backward_jump_sites,
        diagnostics.admitted_sites,
        diagnostics.compile_attempts,
        diagnostics.compile_successes,
        diagnostics.native_region_runs,
        diagnostics.analysis_rejections,
    );
    if quench_runtime::trace::Channel::JsJit.on() {
        assert!(
            diagnostics.native_region_runs > 0,
            "native OSR region never ran; diagnostics: {:?}",
            diagnostics.analysis_rejections
        );
    }
}
