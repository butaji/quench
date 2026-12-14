//! Language-subset regressions, once an integration test binary that compiled its own VM.

use quench_runtime::test_host::TestHost;
use quench_runtime::{Engine, Runtime};
mod bindings_and_eval;
mod closure_environments;
mod compiled_functions;
mod numeric_dispatch;
mod object_slots;
mod promises_and_async;
mod regexp_matching;
mod typed_array_access;

mod private_names;

pub(crate) fn output(source: &str) -> Vec<String> {
    quench_runtime::test_host::on_worker_stack(|| {
        let (host, program) = (
            TestHost::default(),
            Engine::specialize(source, "test.js").unwrap(),
        );
        Runtime::new(host.clone()).execute(&program).unwrap();
        host.lines().clone()
    })
}
