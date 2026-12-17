extern crate quench_layers;
use quench_runtime::{Engine, Runtime, SystemHost};

#[test]
fn a_live_loop_observes_its_own_termination() {
    use std::{thread, time::Duration};

    // Another owner's permanent request must not stop this activation.
    let other = quench_runtime::ExecutionInterrupt::default();
    other.request_termination();
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let handle = runtime.execution_interrupt_handle();
    let unrelated = Engine::specialize(
        "let ok = 0; for (let i = 0; i < 50000; ++i) ok += i; ok;",
        "unrelated.js",
    )
    .unwrap();
    runtime.execute(&unrelated).unwrap();
    let program = Engine::specialize(
        r#"
        function spin(x) {
            for (let i = 0; i < 1000000000; ++i) x = x.next;
            return x;
        }
        const a = {next: null};
        a.next = {next: a};
        spin(a);
        "#,
        "poll.js",
    )
    .unwrap();
    let sender = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        handle.request_termination();
    });
    let result = runtime.execute(&program);
    assert!(
        runtime
            .execution_interrupt_handle()
            .is_termination_requested()
    );
    sender.join().unwrap();
    assert!(result.unwrap_err().is_execution_terminated());
}
