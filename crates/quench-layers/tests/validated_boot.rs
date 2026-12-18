extern crate quench_layers;

use quench_runtime::staged::scalar_realm::closed::io::{HostCallKind, ScalarHost, ScalarValue};
use quench_runtime::{
    Engine, EntryRuntime, ExecutionMode, ExecutionRequest, Host, MemoryPolicy, ResidualProgram,
    SourceKind, Teardown, Value,
};
use std::cell::{Cell, RefCell};

thread_local! {
    static PHASES: RefCell<Vec<quench_runtime::host::PhaseEnd>> = const { RefCell::new(Vec::new()) };
    static PROJECT_CALLS: Cell<usize> = const { Cell::new(0) };
}

struct FallbackHost(Vec<String>);

impl Host for FallbackHost {
    fn write_line(&mut self, text: &str) {
        self.0.push(text.to_owned());
    }

    fn clock_millis(&mut self) -> f64 {
        0.0
    }
}

struct ClosedProbe;

impl ScalarHost for ClosedProbe {
    type Error = &'static str;

    fn argument(&self, _: u32) -> Option<&str> {
        None
    }

    fn coerce(&mut self, _: HostCallKind, _: ScalarValue) -> Result<Value, Self::Error> {
        panic!("declined closed plan must not coerce")
    }

    fn write_line(&mut self, _: Value) -> Result<(), Self::Error> {
        panic!("declined closed plan must not write")
    }
}

fn record_phase(phase: quench_runtime::host::PhaseEnd) {
    PHASES.with_borrow_mut(|phases| phases.push(phase));
}

fn count_invalid_projection(
    _: &FallbackHost,
) -> Option<
    for<'a> fn(&mut quench_runtime::NativeContext<'a>) -> Result<(), quench_runtime::RootedError>,
> {
    PROJECT_CALLS.with(|count| count.set(count.get() + 1));
    None
}

fn module(source: &'static str) -> ResidualProgram {
    Engine::compile_entry(ExecutionRequest {
        source,
        name: "validated_boot.mjs",
        kind: SourceKind::Module,
    })
    .unwrap()
}

fn assert_prepared_once() {
    use quench_runtime::host::PhaseEnd;
    PHASES.with_borrow(|events| {
        assert_eq!(
            events
                .iter()
                .filter(|phase| **phase == PhaseEnd::ProgramPrepared)
                .count(),
            1
        );
    });
}

#[test]
fn declined_closed_entry_reuses_preparation_and_delivers_vm_error_once() {
    use quench_runtime::host::{PhaseEnd, set_default_phase_end};

    set_default_phase_end(record_phase);
    PHASES.with_borrow_mut(Vec::clear);
    let program = module("print('fallback'); throw 7; export {};");
    let prepared = EntryRuntime::<FallbackHost>::prepare_entry(program);
    assert!(PHASES.with_borrow(|events| events == &[PhaseEnd::ProgramPrepared]));

    let prepared =
        match EntryRuntime::<FallbackHost>::try_run_closed_scalar(prepared, &mut ClosedProbe) {
            quench_runtime::ClosedScalarAttempt::Declined(prepared) => prepared,
            quench_runtime::ClosedScalarAttempt::Completed(_) => {
                panic!("unsafe module was admitted")
            }
        };
    let mut error_reached_finish = false;
    EntryRuntime::run_prepared_projected_entry(
        FallbackHost(Vec::new()),
        prepared,
        ExecutionMode::Interpreted,
        MemoryPolicy::Throughput,
        Teardown::Free,
        |runtime, program, execution| {
            error_reached_finish = execution.is_err();
            runtime.finish_deferred_execution(program).unwrap();
            assert_eq!(runtime.host_mut().0, ["fallback"]);
            Ok::<_, ()>(())
        },
        |_| None,
    )
    .unwrap();

    assert!(error_reached_finish);
    assert_prepared_once();
}

#[test]
fn invalid_prepared_entry_delivers_validation_error_without_projection() {
    use quench_runtime::host::{PhaseEnd, set_default_phase_end};

    set_default_phase_end(record_phase);
    PHASES.with_borrow_mut(Vec::clear);
    PROJECT_CALLS.with(|count| count.set(0));
    let prepared = EntryRuntime::<FallbackHost>::prepare_entry(ResidualProgram::default());
    let prepared =
        match EntryRuntime::<FallbackHost>::try_run_closed_scalar(prepared, &mut ClosedProbe) {
            quench_runtime::ClosedScalarAttempt::Declined(prepared) => prepared,
            quench_runtime::ClosedScalarAttempt::Completed(_) => {
                panic!("invalid entry was admitted")
            }
        };
    let mut error_reached_finish = false;
    EntryRuntime::run_prepared_projected_entry(
        FallbackHost(Vec::new()),
        prepared,
        ExecutionMode::Interpreted,
        MemoryPolicy::Throughput,
        Teardown::Free,
        |_, _, execution| {
            error_reached_finish = execution.is_err();
            Ok::<_, ()>(())
        },
        count_invalid_projection,
    )
    .unwrap();

    assert!(error_reached_finish);
    PROJECT_CALLS.with(|count| assert_eq!(count.get(), 0));
    PHASES.with_borrow(|events| {
        assert_eq!(events, &[PhaseEnd::ProgramPrepared]);
    });
}
