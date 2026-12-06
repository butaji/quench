//! Compiled-tier regressions: entries.

use super::*;
use std::{sync::mpsc, thread, time::Duration};
#[path = "entries/native_entries.rs"]
mod native_entries;
#[path = "entries/static_semantic_entries.rs"]
mod static_semantic_entries;

const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[test]
fn compiled_shared_entry_observes_live_termination() {
    let (ready, entered) = mpsc::channel::<()>();
    let (send_handle, receive_handle) = mpsc::channel();
    let (complete, finished) = mpsc::channel();
    let worker = thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || {
            let program = quench_runtime::Engine::specialize(
                r#"
                function spin(n){let x=1;for(let i=0;i<n;i=(i+1)|0)x=x^(x<<13);return x;}
                for(let warm=0;warm<64;warm++)spin(1);
                started();spin(Infinity);
            "#,
                "numeric-jit-interrupt.js",
            )
            .unwrap();
            let host = quench_runtime::test_host::TestHost::default()
                .with_natives(quench_runtime::host_functions![global "started" (0) => started])
                .with_state(Rc::new(ready));
            let mut vm = quench_runtime::test_support::vm(host);
            vm.set_execution_mode(ExecutionMode::Compiled);
            send_handle
                .send(vm.lanes.execution_interrupt.clone())
                .unwrap();
            let budget = quench_runtime::stack::GuestCallGuard::remaining();
            let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
            assert!(error.is_execution_terminated(), "{error}");
            assert_eq!(quench_runtime::stack::GuestCallGuard::remaining(), budget);
            assert_spin_ran_compiled(&vm);
            complete.send(()).unwrap();
        })
        .unwrap();
    let handle = receive_handle.recv_timeout(TIMEOUT).unwrap();
    entered.recv_timeout(TIMEOUT).unwrap();
    thread::sleep(Duration::from_millis(20));
    handle.request_termination();
    finished
        .recv_timeout(TIMEOUT)
        .expect("shared compiled loop must observe live cancellation");
    worker.join().unwrap();
}

/// The `started` native of the termination test: it signals `ready` once the guest starts.
pub(crate) fn started(
    context: &mut quench_runtime::NativeContext<'_>,
    _: quench_runtime::RootId,
    _: &[quench_runtime::RootId],
) -> Result<quench_runtime::RootId, quench_runtime::RootedError> {
    context
        .host_as::<quench_runtime::test_host::TestHost>()
        .state::<mpsc::Sender<()>>()
        .send(())
        .unwrap();
    Ok(context.undefined())
}

/// Checks that `vm` ran the spinning function compiled: its lane body was entered, or its loop's
/// region ran.
fn assert_spin_ran_compiled(vm: &quench_runtime::vm::Vm) {
    use quench_runtime::vm::tier_events::Event;
    let events = vm.tier_events();
    assert!(
        events.count(Event::Entered) + events.count(Event::OsrRun) > 0,
        "the spinning function must run compiled"
    );
}

fn reset_realm_binding(vm: &mut Vm, other: &mut Vm, other_base: usize) {
    // Realm initialization destroys the old heap reservation. Rebuild the
    // caller frame as semantic_program does, then admit the current table;
    // allocators may reuse the address, so pointer inequality is no proof.
    let program = vm.program_state.programs.get(ProgramId::MAIN).unwrap();
    vm.initialize_for_snapshot(&program).unwrap();
    let current = vm.program_state.programs.get(ProgramId::MAIN).unwrap();
    let body = current.function(0);
    let mut frame = Box::new(Frame::empty(ProgramId::MAIN, 0));
    frame
        .registers
        .resize(usize::from(body.registers), Value::UNDEFINED);
    frame
        .locals
        .resize(usize::from(body.locals), Value::UNDEFINED);
    frame.initialized_registers = frame.registers.len();
    vm.call_stack.frames.push(frame);
    vm.call_stack.active_registers = vm.call_stack.frames[0].registers.as_mut_ptr();
    let reset_base = vm.heap_reads().object_record_base().unwrap() as usize;
    assert_binding(vm, reset_base);
    assert_binding(other, other_base);
}

fn assert_binding(vm: &mut Vm, expected: usize) {
    JsStepDispatch::with(vm, ProgramId::MAIN, 0, 0, false, true, |activation, vm| {
        assert_ne!(expected, 0);
        assert_eq!(activation.object_record_base, expected);
        assert_eq!(
            vm.heap_reads().object_record_base().unwrap() as usize,
            expected
        );
    })
    .unwrap();
}

#[test]
fn per_import_callout_counts_use_function_indices_and_escape_json_names() {
    let names = vec![
        (0, 2, "env".to_owned(), "copy\"fast".to_owned()),
        (1, 5, "host\\api".to_owned(), "line\nfeed".to_owned()),
    ];
    let counters = [std::cell::Cell::new(0), std::cell::Cell::new(0)];
    // SAFETY: the pointer covers both initialized counters for their
    // entire use below.
    unsafe {
        note_import_callout_target(counters.as_ptr(), counters.len(), 1);
        note_import_callout_target(counters.as_ptr(), counters.len(), 1);
        note_import_callout_target(counters.as_ptr(), counters.len(), 99);
    }
    assert_eq!(counters[0].get(), 0);
    assert_eq!(counters[1].get(), 2);
    assert_eq!(
        quench_runtime::vm::engine_types::format_import_callout_targets(&names, &counters),
        "{\"function\":1,\"import_index\":5,\"module\":\"host\\\\api\",\"name\":\"line\\nfeed\",\"count\":2}"
    );
    assert_eq!(
        quench_runtime::vm::engine_types::json_string("\u{1}\t"),
        "\"\\u0001\\t\""
    );
}

#[test]
fn root_only_jit_defaults_to_none_and_accepts_explicit_opt_level() {
    assert_eq!(parse_jit_root_opt_level(true, None), Ok("none"));
    assert_eq!(parse_jit_root_opt_level(false, None), Ok("speed"));
    assert_eq!(parse_jit_root_opt_level(true, Some("none")), Ok("none"));
    assert_eq!(parse_jit_root_opt_level(true, Some("speed")), Ok("speed"));
    assert_eq!(
        parse_jit_root_opt_level(true, Some("speed_and_size")),
        Ok("speed_and_size")
    );
    assert_eq!(parse_jit_root_opt_level(true, Some("invalid")), Err(()));
}
