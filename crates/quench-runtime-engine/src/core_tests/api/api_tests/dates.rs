//! Embedding API regressions: dates.

use super::*;

#[test]
fn script_requests_use_the_validated_runtime_boundary() {
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime
        .compile_and_execute(ExecutionRequest::script("print(40 + 2);", "boundary.js"))
        .unwrap();
    assert_eq!(view.lines().as_slice(), ["42"]);
}
