//! A first entry hands the VM to its embedder only after attempting execution.
extern crate quench_layers;

use quench_runtime::{
    Engine, EntryRuntime, ExecutionMode, ExecutionRequest, Host, MemoryPolicy, NativeContext,
    RootedError, SourceKind, Teardown,
};
use std::cell::Cell;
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

thread_local! {
    static PROJECTED_INITIALIZATIONS: Cell<usize> = const { Cell::new(0) };
}

struct ProjectedHost(Vec<String>);

impl Host for ProjectedHost {
    fn write_line(&mut self, text: &str) {
        self.0.push(text.to_owned());
    }

    fn clock_millis(&mut self) -> f64 {
        0.0
    }
}

fn initialize_projected_realm(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
    PROJECTED_INITIALIZATIONS.with(|count| count.set(count.get() + 1));
    let global = cx.global_object();
    let value = cx.number(1.0);
    cx.define_named_data_property_rooted(global, "projected", value, true, true, true)?;
    Ok(())
}

fn projected_initializer(
    _: &ProjectedHost,
) -> Option<for<'a> fn(&mut NativeContext<'a>) -> Result<(), RootedError>> {
    Some(initialize_projected_realm)
}

fn projected_module_request(source: &'static str) -> ExecutionRequest<'static> {
    ExecutionRequest {
        source,
        name: "projected.mjs",
        kind: SourceKind::Module,
    }
}

fn compile_projected_module(
    source: &'static str,
) -> Result<quench_runtime::ResidualProgram, String> {
    Engine::compile_entry(projected_module_request(source)).map_err(|error| format!("{error:?}"))
}

fn run_projected_module(source: &'static str) -> Result<Vec<String>, String> {
    PROJECTED_INITIALIZATIONS.with(|count| count.set(0));
    EntryRuntime::with_projected_entry(
        ProjectedHost(Vec::new()),
        ExecutionMode::Interpreted,
        MemoryPolicy::Throughput,
        Teardown::Free,
        |_| compile_projected_module(source),
        |runtime, _, execution| {
            execution
                .map_err(|error| format!("{error:?}"))
                .map(|()| runtime.host_mut().0.clone())
        },
        projected_initializer,
    )
}

#[test]
fn scalar_module_runs_the_host_projection_after_proof() {
    let source = r#"
        let total = 0;
        for (let i = 0; i < 5; i++) {
            for (let j = 0; j < 7; j++) total += Number(i + j);
        }
    "#;
    assert!(run_projected_module(source).is_ok());
    PROJECTED_INITIALIZATIONS.with(|count| assert_eq!(count.get(), 1));
}

#[test]
fn unsafe_module_shapes_do_not_run_the_host_projection() {
    let cases = [
        "let value = 1; if (Math.random()) value = {}; value;",
        "Date.now();",
        "eval('1');",
        "export const value = 1;",
        "import './missing.mjs';",
    ];
    for source in cases {
        assert!(compile_projected_module(source).is_ok(), "{source}");
        let _ = run_projected_module(source);
        PROJECTED_INITIALIZATIONS.with(|count| assert_eq!(count.get(), 0, "{source}"));
    }
}

#[test]
fn effects_and_non_numeric_console_arguments_fall_back_observably() {
    let cases = [
        (r#"try { throw 7; } catch (error) { console.log("caught", error); }"#, "caught 7"),
        (r#"console.log("text", 2, "tail");"#, "text 2 tail"),
        (r#"let seen = 0; let value = 0; for (let i = 0; i < 5; i++) { value = i === 2 ? {} : i; seen++; } console.log(seen);"#, "5"),
    ];
    for (source, expected) in cases {
        assert!(compile_projected_module(source).is_ok(), "{source}");
        let output = run_projected_module(source).unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(output, [expected], "{source}");
        PROJECTED_INITIALIZATIONS.with(|count| assert_eq!(count.get(), 0, "{source}"));
    }
}
