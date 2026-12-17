//! A first entry hands the VM to its embedder only after attempting execution.
extern crate quench_layers;

use quench_runtime::{
    Engine, EntryRuntime, ExecutionMode, ExecutionRequest, Host, MemoryPolicy, Teardown,
};
use std::rc::Rc;

struct Log(Rc<()>, Vec<String>);

impl Host for Log {
    fn write_line(&mut self, text: &str) {
        self.1.push(text.to_owned());
    }

    fn clock_millis(&mut self) -> f64 {
        0.0
    }
}

#[test]
fn failed_preparation_releases_the_host_without_settling() {
    for policy in [Teardown::Free, Teardown::ProcessExit] {
        let token = Rc::new(());
        let result: Result<(), _> = EntryRuntime::with_deferred_entry(
            Log(token.clone(), Vec::new()),
            ExecutionMode::Interpreted,
            MemoryPolicy::Throughput,
            policy,
            |host| {
                assert!(Rc::ptr_eq(&token, &host.0));
                Engine::compile_entry(ExecutionRequest::script("let =", "bad.js"))
            },
            |_, _, _| panic!("compilation failed before execution"),
        );
        assert!(result.is_err());
        assert_eq!(Rc::strong_count(&token), 1);
    }
}

#[test]
fn host_owns_the_first_job_checkpoint() {
    EntryRuntime::with_deferred_entry(
        Log(Rc::new(()), Vec::new()),
        ExecutionMode::Interpreted,
        MemoryPolicy::Throughput,
        Teardown::Free,
        |host| {
            host.write_line("ready");
            let script = "print('main'); Promise.resolve(9).then(value => print(value));";
            Engine::compile_entry(ExecutionRequest::script(script, "jobs.js"))
        },
        |runtime, program, execution| {
            execution.unwrap();
            assert_eq!(runtime.host_mut().1, ["ready", "main"]);
            runtime.run_host_jobs(program).unwrap();
            assert_eq!(runtime.host_mut().1, ["ready", "main", "9"]);
            runtime.finish_deferred_execution(program).unwrap();
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn execution_errors_reach_the_host() {
    EntryRuntime::with_deferred_entry(
        Log(Rc::new(()), Vec::new()),
        ExecutionMode::Interpreted,
        MemoryPolicy::Throughput,
        Teardown::Free,
        |_| Engine::compile_entry(ExecutionRequest::script("throw 1", "throw.js")),
        |runtime, program, execution| {
            assert!(execution.is_err());
            runtime.finish_deferred_execution(program).unwrap();
            Ok(())
        },
    )
    .unwrap();
}
