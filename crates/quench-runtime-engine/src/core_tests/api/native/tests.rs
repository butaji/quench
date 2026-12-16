use super::*;
use quench_runtime::{Engine, ResidualProgram, test_host::TestHost};
use std::{cell::RefCell, rc::Rc};
#[path = "api_native_tests/callback_reentry.rs"]
mod callback_reentry;
#[path = "api_native_tests/captured_environments.rs"]
mod captured_environments;
#[path = "api_native_tests/descriptors_and_calls.rs"]
mod descriptors_and_calls;
#[path = "api_native_tests/host_state.rs"]
mod host_state;
#[path = "api_native_tests/lazy_groups.rs"]
mod lazy_groups;
#[path = "api_native_tests/module_graphs.rs"]
mod module_graphs;
#[path = "api_native_tests/realm_pacing.rs"]
mod realm_pacing;
#[path = "api_native_tests/snapshots_and_views.rs"]
mod snapshots_and_views;
#[path = "api_native_tests/startup_intrinsics.rs"]
mod startup_intrinsics;
#[path = "api_native_tests/value_operations.rs"]
mod value_operations;
use callback_reentry::*;
use captured_environments::*;
use descriptors_and_calls::*;
use host_state::*;
use module_graphs::*;
use snapshots_and_views::*;
use value_operations::*;

fn probe(c: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    Ok(c.number(42.0))
}

/// Calls each `(operation, alive)` guest function, drops its roots, and checks the remembered
/// value's liveness after collection. Roots are released after each activation returns,
/// avoiding conservative roots held by an active guest frame's locals or registers.
fn assert_remembered_liveness(
    host: fn() -> TestHost,
    program: &ResidualProgram,
    steps: &[(&str, bool)],
) {
    let mut runtime = Runtime::new(host());
    runtime.execute(program).unwrap();
    for &(operation, alive) in steps {
        let global = runtime.global_root().unwrap();
        let key = runtime.string_rooted(operation);
        let function = runtime.get_property_rooted(global, key).unwrap();
        let result = runtime.call_rooted(function, global, &[]).unwrap();
        for root in [result, function, key, global] {
            assert!(runtime.release_root(root));
        }
        runtime.collect(program).unwrap();
        let weak = runtime
            .host_mut()
            .state::<Remembered>()
            .get()
            .expect("remembered constructor");
        assert_eq!(runtime.host_weak_root_is_live(weak), alive, "{operation}");
    }
}
#[path = "api_native_tests/split_host.rs"]
mod split_host;

#[test]
fn native_reentry_preserves_program_ownership_and_propagates_retained_exceptions() {
    let (mut runtime, program, host) = initialized(
        "var argument = {}; var callback = eval('(function(value) { return {payload: value}; })');
         var throwing = eval('(function(value) { throw {payload: value}; })');",
    );
    let global = runtime.global_root().unwrap();
    let callback = property(&mut runtime, global, "callback");
    let throwing = property(&mut runtime, global, "throwing");
    let argument = property(&mut runtime, global, "argument");
    let receiver = runtime.root(Value::UNDEFINED);
    let reenter = runtime.host_function(REENTER).unwrap();
    let result = runtime
        .call_rooted(reenter, receiver, &[callback, argument])
        .unwrap();
    runtime.collect(&program).unwrap();
    assert_payload_is(&mut runtime, result, argument);
    assert_borrowed_roots_released(&mut runtime, &host);
    let rejecting = runtime.host_function(REJECT).unwrap();
    let error = runtime
        .call_rooted(rejecting, receiver, &[result])
        .unwrap_err();
    let exception = error.exception.unwrap();
    assert!(runtime.release_root(result));
    runtime.collect(&program).unwrap();
    assert_payload_is(&mut runtime, exception, argument);
    assert!(runtime.release_root(exception));
    let error = runtime
        .call_rooted(reenter, receiver, &[throwing, argument])
        .unwrap_err();
    let exception = error.exception.unwrap();
    runtime.collect(&program).unwrap();
    assert_payload_is(&mut runtime, exception, argument);
    assert_borrowed_roots_released(&mut runtime, &host);
    assert!(runtime.release_root(exception));
}

fn assert_payload_is(runtime: &mut Runtime<TestHost>, object: RootId, expected: RootId) {
    let payload = property(runtime, object, "payload");
    assert_eq!(
        runtime.rooted_value(payload),
        runtime.rooted_value(expected)
    );
}

fn assert_borrowed_roots_released(runtime: &mut Runtime<TestHost>, host: &TestHost) {
    for root in &host.state::<RefCell<State>>().borrow().borrowed {
        assert!(!runtime.root_is_live(*root));
    }
}

#[path = "api_native_tests/ahead_behaviour.rs"]
mod ahead_behaviour;
#[path = "api_native_tests/eager_images.rs"]
mod eager_images;
