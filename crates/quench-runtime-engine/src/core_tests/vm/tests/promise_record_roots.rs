//! VM regressions: promise record roots.

use super::*;

/// The program of `unreachable_promise_callback_and_aggregate_cycles_are_collected`. A species
/// other than %Promise% keeps a real capability; %Promise% reactions settle their promise directly.
const PROMISE_OWNER_CYCLES_SOURCE: &str = "function make() { var p = new Promise(() => {}), q = new Promise(() => {}), value = {}; q.constructor = { [Symbol.species]: function (executor) { return new Promise(executor); } }; var handler = () => value; return [p, q, p.then(handler), q.then(handler), p.finally(handler), Promise.all([p])]; }";

/// Runs `make` of `PROMISE_OWNER_CYCLES_SOURCE`, asserting it makes six promises, and returns the
/// array holding them with every owner-table key that references one of them.
fn promise_owner_cycles(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
) -> (Value, Vec<Value>) {
    vm.execute(program).unwrap();
    let name = vm.intern_atom("make");
    let factory = vm.own_property(vm.core.realm.globals, name).unwrap();
    let values = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let promises: Vec<_> = vm
        .heap
        .array_elements(values)
        .unwrap()
        .iter()
        .filter(|value| vm.is_promise(*value))
        .collect();
    assert_eq!(promises.len(), 6);
    let owners: Vec<_> = promises
        .iter()
        .chain(vm.core.realm.promise.finally_handler_callbacks.keys())
        .chain(vm.core.realm.promise.aggregates.keys())
        .chain(vm.core.realm.promise.aggregate_jobs.keys())
        .chain(vm.core.realm.promise.reaction_capabilities.keys())
        .copied()
        .collect();
    (values, owners)
}

#[test]
fn unreachable_promise_callback_and_aggregate_cycles_are_collected() {
    let mut vm = Vm::new(TestHost::default());
    let program =
        Engine::specialize(PROMISE_OWNER_CYCLES_SOURCE, "promise-owner-cycles.js").unwrap();
    let (values, owners) = promise_owner_cycles(&mut vm, &program);
    assert!(!vm.core.realm.promise.finally_handler_callbacks.is_empty());
    assert!(!vm.core.realm.promise.aggregates.is_empty());
    assert!(!vm.core.realm.promise.aggregate_jobs.is_empty());
    assert!(!vm.core.realm.promise.reaction_capabilities.is_empty());
    let weak: Vec<_> = owners
        .iter()
        .map(|owner| vm.core.heap.weak_handle(*owner).unwrap())
        .collect();
    let root = vm.core.heap.root(values);
    vm.collect_now(&program);
    assert!(
        weak.iter()
            .all(|handle| vm.core.heap.weak_value(*handle).is_some())
    );
    assert!(vm.core.heap.release_root(root));
    vm.collect_now(&program);
    assert!(
        weak.iter()
            .all(|handle| vm.core.heap.weak_value(*handle).is_none())
    );
    assert!(vm.core.realm.promise.finally_handler_callbacks.is_empty());
    assert!(vm.core.realm.promise.aggregates.is_empty());
    assert!(vm.core.realm.promise.aggregate_jobs.is_empty());
    assert!(vm.core.realm.promise.reaction_capabilities.is_empty());
}

#[test]
fn finished_jobs_release_their_values_while_the_queue_keeps_draining() {
    // A job leaves the queue before it runs, so a value only its arguments held is
    // collectable while later jobs of the same drain still run: its cleanup is observed
    // inside the await loop instead of never. Each iteration allocates at least one cell,
    // so the bound lets the drain pass the collection headroom several times. Memory-first
    // pacing collects soonest, which keeps the drain short.
    let policy = quench_runtime::MemoryPolicy::MemoryFirst;
    let iterations = 4 * quench_runtime::heap::full_collection_allocation_bound(policy);
    let source = format!(
        "var finalized = false, registry = new FinalizationRegistry(function () {{ finalized = true; }});\n\
         function make() {{ var o = {{}}; registry.register(o, 0); return o; }}\n\
         var result = 'pending';\n\
         (async function () {{\n\
           await Promise.resolve(make());\n\
           for (var i = 0; i < {iterations} && !finalized; i++) await {{ i: i }};\n\
           result = String(finalized);\n\
         }})();"
    );
    assert_eq!(global_text_under(policy, &source, "result"), "true");
}

#[test]
fn promise_record_edges_follow_promise_and_resolver_lifetime() {
    let mut vm = Vm::new(TestHost::default());
    let promise = vm.promise_object().unwrap();
    let result = vm.object();
    let program = Engine::specialize("print(0);", "realm-promises.js").unwrap();
    let owner_atom = vm.intern_atom("owner");
    vm.set_property(result, owner_atom, promise).unwrap();
    vm.promise_settle(
        &program,
        promise,
        super::super::promise::PromiseState::Fulfilled,
        result,
    )
    .unwrap();
    let promise_weak = vm.core.heap.weak_handle(promise).unwrap();
    let result_weak = vm.core.heap.weak_handle(result).unwrap();
    let promise_root = vm.core.heap.root(promise);
    vm.collect_now(&program);

    assert!(vm.core.heap.is_live(promise));
    assert!(vm.core.heap.is_live(result));
    assert_eq!(
        vm.promise_record(promise).map(|record| record.result()),
        Some(result)
    );
    let (resolve, _) = vm.promise_resolving_functions(promise);
    let resolver_root = vm.core.heap.root(resolve);
    assert!(vm.core.heap.release_root(promise_root));
    vm.collect_now(&program);
    assert_eq!(vm.core.heap.weak_value(promise_weak), Some(promise));
    assert_eq!(vm.core.heap.weak_value(result_weak), Some(result));
    assert!(vm.core.heap.release_root(resolver_root));
    vm.collect_now(&program);
    assert!(vm.core.heap.weak_value(promise_weak).is_none());
    assert!(vm.core.heap.weak_value(result_weak).is_none());
    assert!(!vm.core.heap.is_live(promise));
}

#[test]
fn pending_jobs_use_the_shared_interpreter_after_root_release() {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize("print(0);", "job.js").unwrap();
    vm.initialize(&program).unwrap();
    let callback = vm.native_value(quench_runtime::heap::Native::Print);
    let callback_root = vm.root(callback);
    let argument_root = vm.root(Value::number(7.0));
    let argument = vm.root_value(argument_root).unwrap();
    vm.enqueue_job(callback, vec![argument]);
    assert!(vm.release_root(callback_root));
    assert!(vm.release_root(argument_root));
    vm.drain_jobs(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["7"]);
}

#[test]
fn internal_promise_then_handlers_survive_species_reentry_and_release_after_jobs() {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = Engine::specialize(
        "var promise = Promise.resolve(1); Object.defineProperty(promise, 'constructor', {get() {$262.gc(); return Promise;}});",
        "internal-then-owner.js",
    ).unwrap();
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("promise");
    let promise = vm.own_property(vm.core.realm.globals, name).unwrap();
    let held = vm
        .heap
        .alloc(quench_runtime::heap::Cell::Error("handler state".into()));
    let weak = vm.core.heap.weak_handle(held).unwrap();
    let handler = vm.native_with_env(Native::Print, held);
    vm.promise_then(&program, promise, handler, Value::UNDEFINED)
        .unwrap();
    assert_eq!(vm.core.heap.weak_value(weak), Some(held));
    assert!(vm.call_stack.active_call_roots.is_empty());
    vm.drain_jobs(&program).unwrap();
    vm.collect_now(&program);
    assert!(vm.core.heap.weak_value(weak).is_none());
}

/// The receivers of `promise_finally_restores_roots_after_each_effect_completion`: each object
/// literal, whether its `finally` call fails, and whether the handler is callable.
const FINALLY_RECEIVER_CASES: [(&str, bool, bool); 6] = [
    (
        "({get constructor() {$262.gc(); throw 'constructor';}})",
        true,
        false,
    ),
    ("({constructor: {[Symbol.species]: () => {}}})", true, false),
    (THROWING_THEN_RECEIVER, true, false),
    (
        "({constructor: undefined, get then() {$262.gc(); return function() {$262.gc(); throw 'call';};}})",
        true,
        false,
    ),
    (
        "({constructor: undefined, get then() {$262.gc(); return function(a,b) {$262.gc(); return a === b ? 42 : 0;};}})",
        false,
        false,
    ),
    (THROWING_THEN_RECEIVER, true, true),
];

/// A receiver whose `then` collects and throws.
const THROWING_THEN_RECEIVER: &str =
    "({constructor: undefined, get then() {$262.gc(); throw 'then';}})";

#[test]
fn promise_finally_restores_roots_after_each_effect_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (source, fails, callable) in FINALLY_RECEIVER_CASES {
            let program = compile(
                &format!("function create() {{return {source};}} function createHandler() {{return function() {{}};}}"),
                "finally-roots.js",
            )
            .unwrap();
            assert_finally_restores_roots(&program, source, fails, callable);
        }
    }
}

/// Calls `finally` on the `create()` receiver of `source` with a handler, asserting the outcome,
/// that the call restores the roots, and that it releases its receiver and handler.
fn assert_finally_restores_roots(
    program: &quench_runtime::ResidualProgram,
    source: &str,
    fails: bool,
    callable: bool,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let atom = vm.intern_atom("create");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let receiver = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let handler = if callable {
        let atom = vm.intern_atom("createHandler");
        let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
        vm.call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap()
    } else {
        vm.object()
    };
    let receiver_weak = vm.core.heap.weak_handle(receiver).unwrap();
    let handler_weak = vm.core.heap.weak_handle(handler).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let incoming = vm.call_stack.active_call_roots.len();
    let result = vm.call_native(program, Native::PromiseFinally, receiver, &[handler]);
    assert_eq!(result.is_err(), fails, "{source}");
    if !fails {
        assert_eq!(result.unwrap(), Value::number(42.0));
    }
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{source}");
    assert_eq!(vm.call_stack.active_call_roots.len(), incoming, "{source}");
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(receiver_weak).is_none(), "{source}");
    assert!(vm.core.heap.weak_value(handler_weak).is_none(), "{source}");
}
