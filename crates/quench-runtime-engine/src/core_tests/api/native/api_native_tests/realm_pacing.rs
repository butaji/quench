//! A fresh builtin graph leaves room for user code. Hosts and explicit
//! requests still reach the collector on the first mutator interval.
use super::{Engine, NativeContext, RootedError, Runtime, TestHost};
use quench_runtime::{ExecutionMode, MemoryPolicy};

fn interpreted(host: TestHost) -> Runtime<TestHost> {
    let mut runtime = Runtime::new(host);
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    runtime.set_memory_policy(MemoryPolicy::MemoryFirst);
    runtime
}

#[test]
fn fresh_builtins_leave_a_young_interval_without_hiding_explicit_collection() {
    let program = Engine::specialize("void 0", "empty.js").unwrap();
    let mut runtime = interpreted(TestHost::default());
    for _ in 0..2 {
        runtime.execute(&program).unwrap();
        runtime.collect_if_due(&program).unwrap();
        assert_eq!(runtime.collection_epoch(), 0);
        runtime.collect(&program).unwrap();
        assert_eq!(runtime.collection_epoch(), 1);
    }
}

#[test]
fn host_initialization_still_spends_the_first_young_interval() {
    fn allocate(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        for _ in 0..8192 {
            let object = context.create_bare_object();
            assert!(context.release_root(object));
        }
        Ok(())
    }

    let program = Engine::specialize("void 0", "host.js").unwrap();
    let mut runtime = interpreted(TestHost::default().with_install(allocate));
    runtime.execute(&program).unwrap();
    runtime.collect_if_due(&program).unwrap();
    assert!(runtime.collection_epoch() > 0);
}

#[test]
fn large_program_constants_spend_the_first_young_interval() {
    let source = format!("var text = '{}';", "x".repeat(1024 * 1024));
    let program = Engine::specialize(&source, "constant.js").unwrap();
    let mut runtime = interpreted(TestHost::default());
    runtime.execute(&program).unwrap();
    runtime.collect_if_due(&program).unwrap();
    assert!(runtime.collection_epoch() > 0);
}
