//! Compiled runtime tests: slots: widening.

use crate::compiled_ext_traits::*;

use super::*;

#[test]
fn jit_loop_slots_preserve_widening_and_reentry() {
    let source = concat!(
        "run({count:4096,value:0},1);\n",
        include_str!("../../../../quench-runtime/tests/fixtures/loop-slot-lifetime.js"),
        "\nthrow 42;"
    );
    for typescript in [false, true] {
        let program = if typescript {
            quench_runtime::Engine::specialize_typescript(source, "jit-loop-slots.cts")
        } else {
            quench_runtime::Engine::specialize(source, "jit-loop-slots.cjs")
        }
        .unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::Compiled);
        let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::integer(42)), "{error}");
    }
}

#[test]
fn typed_native_loops_preserve_stores_in_native_only_and_unspecialized_execution() {
    let source = "function tail(node) { while(node.next!==null) { node.mark=node.mark+1; node=node.next; } return node; } const end={next:null,mark:0}; const head={next:end,mark:0}; for(let i=0;i<40;i++) { if(tail(head)!==end) throw 'identity'; } throw head.mark;";
    for specialized in [false, true] {
        let mut program =
            quench_runtime::Engine::specialize(source, "native-loop-store.js").unwrap();
        program.specialized = specialized;
        let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::NativeOnly);
        let error = vm.execute_native_program(&native, true).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::number(40.0)));
    }
}
