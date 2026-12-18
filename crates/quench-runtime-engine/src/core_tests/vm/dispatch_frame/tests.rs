use super::*;
use crate::ext_traits::*;
use crate::native_program::NativeJsProgramOps1 as _;

#[test]
fn native_cursors_leave_interpreter_decoding_cold() {
    let program = quench_runtime::Engine::specialize(
        "var n = 3; while (n > 0) n--; throw n;",
        "native-cursor.js",
    )
    .unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
    let mut vm = Vm::new(quench_runtime::test_host::TestHost::default());
    vm.set_execution_mode(ExecutionMode::NativeOnly);
    let error = vm.execute_native_program(&native, true).unwrap_err();
    assert_eq!(error.thrown_value(), Some(Value::number(0.0)));
    for mode in [ExecutionMode::NativeOnly, ExecutionMode::Compiled] {
        vm.set_execution_mode(mode);
        let cursor = vm.general_cursor(ProgramId::MAIN, native.residual(), 0, true);
        assert!(
            cursor.decoded.is_null(),
            "linked code must not expand interpreter instructions"
        );
        assert!(
            cursor.lane.is_null() && cursor.back_edges.is_none(),
            "linked code must not prepare an interpreter lane"
        );
    }

    let mut interpreter = Vm::new(quench_runtime::test_host::TestHost::default());
    interpreter.initialize_for_snapshot(&program).unwrap();
    let cursor = interpreter.general_cursor(ProgramId::MAIN, &program, 0, false);
    assert!(
        !cursor.decoded.is_null(),
        "an interpreted loop still expands its dispatch cache"
    );
    let error = interpreter.execute(&program).unwrap_err();
    assert_eq!(error.thrown_value(), Some(Value::number(0.0)));
}

#[test]
fn cold_loop_keeps_packed_code_when_the_lane_counts_edges() {
    use quench_runtime::{Engine, EntryRuntime, ExecutionMode, MemoryPolicy, SystemHost, Teardown};
    use std::{borrow::Cow, rc::Rc};
    let source = r#"
        function dormant() {
            function nested(n) { while (n > 0) n--; return n; }
            return nested(2);
        }
        let n = 4;
        while (n > 0) n--;
        if (n !== 0) throw n;
    "#;
    let program = Rc::new(Engine::specialize(source, "cold-records.js").unwrap());
    assert!(matches!(
        program.function(0).lane_instructions(),
        Cow::Owned(_)
    ));
    EntryRuntime::run_script(
        SystemHost,
        program.clone(),
        ExecutionMode::Interpreted,
        MemoryPolicy::MemoryFirst,
        Teardown::Free,
    )
    .unwrap();
    let root = program.function(0);
    let packed = matches!(root.lane_instructions(), Cow::Owned(_));
    assert_eq!(packed, quench_runtime::host::HostProfile::standard().runs_lane);
    let single = root.instruction_at(0);
    let unit = root.with_unit_code(&[single], root.registers).unwrap();
    assert_eq!(unit.lane_instructions().as_ref(), &[single]);
}
