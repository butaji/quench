//! VM regressions: js jit compilation.

use super::*;

/// The `source` text of `js_jit_compiles_hot_numeric_functions_and_guards_polymorphic_inputs`.
const JS_JIT_COMPILES_HOT_NUMERIC_FUNCTIONS_AND_GUARDS_POLYMORPHIC_INPUTS_SOURCE: &str = r#"
      function add(left, right) { return left + right; }
      function subtract(left, right) { return left - right; }
      function divide(left, right) { return left / right; }
      function plusOne(value) { return value + 1; }
      for (let index = 0; index < 40; index++) {
        if (add(index, 2) !== index + 2) throw new Error('numeric result');
        if (subtract(index + 2, 2) !== index) throw new Error('numeric subtraction result');
        if (divide(index + 1, 2) !== (index + 1) / 2) throw new Error('division result');
        if (plusOne(index) !== index + 1) throw new Error('numeric constant result');
      }
      if (add('value:', 2) !== 'value:2') throw new Error('guard fallback');
      if (plusOne('value') !== 'value1') throw new Error('constant string fallback');
      if (add(1n, 2n) !== 3n) throw new Error('BigInt fallback');
      let bigintAdditionThrew = false;
      try { plusOne(1n); } catch (error) { bigintAdditionThrew = error instanceof TypeError; }
      if (!bigintAdditionThrew) throw new Error('constant BigInt fallback');
      let coercions = 0;
      const boxed = { valueOf() { coercions++; return 3; } };
      if (add(boxed, 4) !== 7 || coercions !== 1) throw new Error('effectful fallback');
      if (plusOne(boxed) !== 4 || coercions !== 2) throw new Error('constant effectful fallback');
      if (!(new add(1, 2) instanceof add)) throw new Error('constructor unwind');
      if (!Object.is(divide(-0, 2), -0)) throw new Error('signed zero');
      if (!Number.isNaN(divide(0, 0))) throw new Error('NaN');
      if (divide(1, 0) !== Infinity) throw new Error('infinity');
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn js_jit_compiles_hot_numeric_functions_and_guards_polymorphic_inputs() {
    let source = JS_JIT_COMPILES_HOT_NUMERIC_FUNCTIONS_AND_GUARDS_POLYMORPHIC_INPUTS_SOURCE;
    let program = Engine::compile(quench_runtime::ExecutionRequest {
        source,
        name: "js-jit-number-guard.js",
        kind: quench_runtime::SourceKind::Script,
    })
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();

    for function in [1, 2, 3, 4] {
        assert!(matches!(
            vm.programs
                .js_tier(quench_runtime::vm::program_store::ProgramId::MAIN, function),
            Some(quench_runtime::vm::program_store::JsTierState::Compiled(_))
        ));
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn js_jit_compiles_int32_bitwise_helpers_and_guards_the_domain() {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        r#"
          function mask(value) { return value ^ 7; }
          for (let index = -20; index < 20; index++) {
            if (mask(index) !== (index ^ 7)) throw Error('int32 bitwise');
          }
          if (mask(2.5) !== (2 ^ 7)) throw Error('fraction fallback');
          if (mask(4294967296) !== 7) throw Error('range fallback');
          if (mask(4294967295) !== (-1 ^ 7)) throw Error('unsigned range fallback');
          if (mask(NaN) !== 7) throw Error('non-finite fallback');
          if (mask('13') !== 10) throw Error('coercion fallback');
          let bigintThrew = false;
          try { mask(13n); } catch (error) { bigintThrew = error instanceof TypeError; }
          if (!bigintThrew) throw Error('bigint fallback');
        "#,
        "js-jit-int32-bitwise.js",
    ))
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();
    let mask = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .or_else(|| function.header().inferred_name)
                .is_some_and(|atom| &program.atoms[atom as usize] == "mask")
        })
        .unwrap() as u32;
    assert!(matches!(
        vm.programs
            .js_tier(quench_runtime::vm::program_store::ProgramId::MAIN, mask),
        Some(quench_runtime::vm::program_store::JsTierState::Compiled(_))
    ));
}


#[test]
#[cfg(not(quench_profiled))]
fn js_jit_field_guard_observes_reassigned_parameter() {
    let source = r#"
      function read(object, replacement) { object = replacement; return object.value + 1; }
      const object = {value: 7};
      for (let i = 0; i < 40; i++) {
        if (read(object, object) !== 8) throw Error('receiver cache warmup');
      }
      for (let i = 0; i < 80; i++) {
        if (!Number.isNaN(read(object, 5))) throw Error('reassigned field receiver');
      }
    "#;
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        source,
        "js-jit-reassigned-receiver.js",
    ))
    .unwrap();
    let mut interpreter = Vm::new(TestHost::default());
    interpreter.execute(&program).unwrap();
    let mut compiled = Vm::new(TestHost::default());
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.execute(&program).unwrap();
}


