//! Language-subset regressions, once an integration test binary that compiled its own VM.

use crate::test_host::TestHost;
use crate::{Engine, Runtime};
mod compiled_functions;
mod object_slots;
mod numeric_dispatch;
mod bindings_and_eval;
mod promises_and_async;
mod regexp_matching;
mod closure_environments;
mod typed_array_access;


mod private_names;

pub(crate) fn output(source: &str) -> Vec<String> {
    crate::test_host::on_worker_stack(|| {
        let (host, program) = (TestHost::default(), Engine::specialize(source, "test.js").unwrap());
        Runtime::new(host.clone()).execute(&program).unwrap();
        host.lines().clone()
    })
}
