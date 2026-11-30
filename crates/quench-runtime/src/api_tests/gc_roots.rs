//! Embedding API regressions: gc roots.

use super::*;

#[test]
fn regression_collecting_getters_keep_current_instruction_registers() {
    assert_output_in_execution_modes(
        r#"
            var source = {get first() {return {answer: 42};}, get second() {$262.gc(); return 7;}};
            print([source.first, source.second][0].answer);
            print(({first: source.first, second: source.second}).first.answer);
            function first(left, right) {return left.answer;}
            print(first(source.first, source.second));
            "#,
        &["42", "42", "42"],
    );
}

#[test]
fn regression_spread_and_aggregate_lists_survive_collection() {
    assert_output_in_execution_modes(
        r#"
            for (var mode of ['spread', 'aggregate']) {
                var nextReads = 0;
                var source = {[Symbol.iterator]() {
                    var index = 0;
                    return {get next() {
                        nextReads++;
                        $262.gc();
                        return function() {
                            $262.gc();
                            if (index === 3) return {done: true};
                            return {get done() {$262.gc(); return false;}, value: {rank: ++index}};
                        };
                    }};
                }};
                var result = mode === 'spread' ? [...source] : new AggregateError(source).errors;
                print(result.length);
                print(result.map(value => value.rank).join(','));
                print(nextReads);
            }
            var cause = {marker: 7};
            var error = new AggregateError([{rank: 1}], {toString() {$262.gc(); return 'message';}}, {
                get cause() {$262.gc(); return cause;}
            });
            print(error.message);
            print(error.cause === cause);
            print(error.errors[0].rank);
            print(Object.getOwnPropertyDescriptor(error, 'errors').enumerable);
            "#,
        &[
            "3", "1,2,3", "1", "3", "1,2,3", "1", "message", "true", "1", "false",
        ],
    );
}

#[test]
fn regression_reduction_accumulators_survive_guest_collection() {
    assert_output_in_execution_modes(
        r#"
            for (var method of ['reduce', 'reduceRight']) {
                var source = [0, 1];
                Object.defineProperty(source, method === 'reduce' ? '1' : '0', {
                    get() { $262.gc(); return 1; }
                });
                print(source[method]((accumulator, value) => ({sum: accumulator.sum + 1}), {sum: 40}).sum);
                var seed = [0, 1];
                Object.defineProperty(seed, method === 'reduce' ? '0' : '1', {
                    get() { return {sum: 40}; }
                });
                Object.defineProperty(seed, method === 'reduce' ? '1' : '0', {
                    get() { $262.gc(); return {sum: 2}; }
                });
                print(seed[method]((accumulator, value) => ({sum: accumulator.sum + value.sum})).sum);
                var proxy = new Proxy([0, 1], {
                    has(target, key) { $262.gc(); return Reflect.has(target, key); }
                });
                print(proxy[method]((accumulator, value) => ({sum: accumulator.sum + 1}), {sum: 40}).sum);
                print(new Uint8Array([0, 1])[method]((accumulator, value) => {
                    $262.gc();
                    return {sum: accumulator.sum + 1};
                }, {sum: 40}).sum);
            }
            "#,
        &["42", "42", "42", "42", "42", "42", "42", "42"],
    );
}

#[test]
fn regression_flattened_values_survive_collection() {
    assert_output_in_execution_modes(
        r#"
            var source = [0, 1];
            Object.defineProperty(source, '0', {get() { return [{answer: 42}]; }});
            Object.defineProperty(source, '1', {get() { $262.gc(); return [{answer: 43}]; }});
            print(source.flat().map(value => value.answer).join(','));
            print([0, 1].flatMap(value => {
                $262.gc();
                return [{answer: 44 + value}];
            }).map(value => value.answer).join(','));
            "#,
        &["42,43", "44,45"],
    );
}

#[test]
fn regression_closure_identity_survives_collection() {
    assert_output_in_execution_modes(
        r#"
            function factory(value) {
                return function self() {
                    print(self === arguments.callee);
                    $262.gc();
                    return value;
                };
            }
            var first = factory(42);
            var second = factory(43);
            $262.gc();
            print(first());
            print(second());
            $262.gc();
            print(first());
            "#,
        &["true", "42", "true", "43", "true", "42"],
    );
}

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
