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

#[test]
fn prepared_module_announces_completion_before_guest_code() {
    use quench_runtime::host::{PhaseEnd, set_default_phase_end};
    use std::cell::RefCell;

    thread_local! {
        static PHASES: RefCell<Vec<PhaseEnd>> = const { RefCell::new(Vec::new()) };
    }
    set_default_phase_end(|end| PHASES.with_borrow_mut(|phases| phases.push(end)));

    #[derive(Default)]
    struct Observer(Vec<PhaseEnd>);
    impl Host for Observer {
        fn write_line(&mut self, _: &str) {
            PHASES.with_borrow(|phases| self.0.extend_from_slice(phases));
        }

        fn clock_millis(&mut self) -> f64 {
            0.0
        }
    }

    let module = ExecutionRequest {
        source: "print('module'); export {};",
        name: "main.mjs",
        kind: quench_runtime::SourceKind::Module,
    };
    let script = ExecutionRequest::script("print('script');", "bootstrap.js");
    let compiled = [PhaseEnd::ProgramPrepared, PhaseEnd::RealmBuilt, PhaseEnd::EntryCompiled];
    let bootstrap = [PhaseEnd::ProgramPrepared, PhaseEnd::RealmBuilt];
    for (request, expected) in [(module, &compiled[..]), (script, &bootstrap[..])] {
        PHASES.with_borrow_mut(Vec::clear);
        EntryRuntime::with_deferred_entry(
            Observer::default(),
            ExecutionMode::Interpreted,
            MemoryPolicy::Throughput,
            Teardown::Free,
            |_| Engine::compile_entry(request),
            |runtime, program, execution| {
                execution.unwrap();
                assert_eq!(runtime.host_mut().0, expected);
                PHASES.with_borrow(|phases| assert_eq!(phases, expected));
                runtime.finish_deferred_execution(program).unwrap();
                Ok(())
            },
        )
        .unwrap();
    }

    // Reusable runtime installation is not a first-entry preparation.
    let mut runtime = quench_runtime::Runtime::new(Observer::default());
    let empty = Engine::specialize("0", "reset.js").unwrap();
    for _ in 0..2 {
        PHASES.with_borrow_mut(Vec::clear);
        runtime.execute(&empty).unwrap();
        PHASES.with_borrow(|phases| assert!(!phases.contains(&PhaseEnd::ProgramPrepared)));
    }
}
