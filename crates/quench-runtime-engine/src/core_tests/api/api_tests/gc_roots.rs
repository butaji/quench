//! Embedding API regressions: gc roots.

use super::*;

#[test]
fn finalization_registry_drains_collected_targets_after_their_root_is_cleared() {
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime
        .compile_and_execute(ExecutionRequest::script(
            "var registry = new FinalizationRegistry(function(held) { print(held); }); var target = {}; registry.register(target, 7); target = undefined; for (var i = 0; i < 1200000; i = i + 1) { var temporary = {}; } print(\"done\");",
            "finalization-drain.js",
        ))
        .unwrap();
    assert_eq!(view.lines().as_slice(), ["done", "7"]);
}

#[test]
fn stale_root_cannot_enqueue_a_job() {
    let mut runtime = Runtime::new(TestHost::default().with_test262());
    let root = runtime.root(Value::UNDEFINED);
    assert!(runtime.release_root(root));
    assert!(!runtime.enqueue_rooted_job(root, &[]));
}

#[test]
fn root_handles_cannot_cross_runtime_boundaries() {
    let mut owner = Runtime::new(TestHost::default().with_test262());
    let mut other = Runtime::new(TestHost::default().with_test262());
    let owned_root = owner.root(Value::number(1.0));
    let other_root = other.root(Value::number(2.0));

    assert!(!other.root_is_live(owned_root));
    assert!(!other.update_root(owned_root, Value::number(3.0)));
    assert!(!other.release_root(owned_root));
    assert!(!other.enqueue_rooted_job(owned_root, &[]));
    assert!(other.root_is_live(other_root));
}

#[test]
fn explicit_collection_preserves_runtime_roots() {
    let mut runtime = Runtime::new(TestHost::default().with_test262());
    let program = Engine::specialize("print(0);", "collect.js").unwrap();
    runtime.execute(&program).unwrap();
    let root = runtime.root(Value::number(42.0));
    runtime.collect(&program).unwrap();
    assert!(runtime.root_is_live(root));
    assert!(runtime.release_root(root));
}

#[test]
fn rooted_execution_completion_survives_collection() {
    let mut runtime = Runtime::new(TestHost::default().with_test262());
    let program = Engine::specialize("print('ran');", "rooted-result.js").unwrap();
    let completion = runtime.execute_rooted(&program).unwrap();

    assert!(runtime.root_is_live(completion));
    runtime.collect(&program).unwrap();
    assert!(runtime.root_is_live(completion));
    assert!(runtime.release_root(completion));
    assert!(!runtime.root_is_live(completion));
}
