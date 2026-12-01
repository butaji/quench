use super::*;
use crate::{Engine, ResidualProgram, test_host::TestHost};
use std::{cell::RefCell, rc::Rc};
mod callback_reentry;
mod captured_environments;
mod descriptors_and_calls;
mod host_state;
mod lazy_groups;
mod module_graphs;
mod snapshots_and_views;
mod startup_intrinsics;
mod value_operations;
use callback_reentry::*;
use captured_environments::*;
use descriptors_and_calls::*;
use host_state::*;
use lazy_groups::*;
use module_graphs::*;
use snapshots_and_views::*;
use startup_intrinsics::*;
use value_operations::*;

fn probe(c: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    Ok(c.number(42.0))
}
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
    let payload = property(&mut runtime, result, "payload");
    assert_eq!(
        runtime.rooted_value(payload),
        runtime.rooted_value(argument)
    );
    for root in &host.state::<RefCell<State>>().borrow().borrowed {
        assert!(!runtime.root_is_live(*root));
    }
    let rejecting = runtime.host_function(REJECT).unwrap();
    let error = runtime
        .call_rooted(rejecting, receiver, &[result])
        .unwrap_err();
    let exception = error.exception.unwrap();
    assert!(runtime.release_root(result));
    runtime.collect(&program).unwrap();
    let payload = property(&mut runtime, exception, "payload");
    assert_eq!(
        runtime.rooted_value(payload),
        runtime.rooted_value(argument)
    );
    assert!(runtime.release_root(exception));
    let error = runtime
        .call_rooted(reenter, receiver, &[throwing, argument])
        .unwrap_err();
    let exception = error.exception.unwrap();
    runtime.collect(&program).unwrap();
    let payload = property(&mut runtime, exception, "payload");
    assert_eq!(
        runtime.rooted_value(payload),
        runtime.rooted_value(argument)
    );
    for root in &host.state::<RefCell<State>>().borrow().borrowed {
        assert!(!runtime.root_is_live(*root));
    }
    assert!(runtime.release_root(exception));
}

#[path = "api_native_tests/ahead_behaviour.rs"]
mod ahead_behaviour;
#[path = "api_native_tests/eager_images.rs"]
mod eager_images;
