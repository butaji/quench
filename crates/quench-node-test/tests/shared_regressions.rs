//! Complex guest regressions not owned by the upstream conformance suites.

mod support;

use quench_stack::verdict::Verdict;
use support::{matches_node as run_regression, observe_node_source, observe_source};

#[macro_use]
#[path = "support/fixture.rs"]
mod fixture;
regression!(strict_assert_aliases_preserve_identity_and_strict_comparison);

const DELETED_GLOBAL_READ_SOURCE: &str = r#"
globalThis.LateGlobal = 1;
function read() { try { return LateGlobal; } catch (error) { return error.name; } }
for (let i = 0; i < 20; i++) read();
delete globalThis.LateGlobal;
console.log(String(read()));
"#;

/// A lane read of a global name whose site cached the binding must raise once the global
/// object's property is deleted, as the binding's [[Get]] on an absent name does
/// (7c042285b): Node's global object reaches the miss path the runtime CLI's does not.
#[test]
fn deleted_global_read_in_a_warmed_function_raises_reference_error() {
    let node = observe_node_source(DELETED_GLOBAL_READ_SOURCE);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    assert_eq!(
        String::from_utf8_lossy(&node.stdout).trim(),
        "ReferenceError"
    );
    let quench = observe_source(DELETED_GLOBAL_READ_SOURCE);
    assert_eq!(quench.outcome(), Verdict::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout);
}

const WARMED_CLASS_CONSTRUCTOR_STILL_REJECTS_CALLS_WITHOUT_NEW_SOURCE: &str = r#"
class A { #e; x = 1; constructor(a) { this.#e = a; } get e() { return this.#e; } }
let sum = 0;
for (let i = 0; i < 50; i++) sum += new A(i).e + new A(i).x;
function call(f) { return f(1); }
const errors = [];
for (let i = 0; i < 50; i++) { try { call(A); errors.push('none'); } catch (error) { errors.push(error.name); } }
class R { constructor(o) { if (o) return o; } }
const marker = {};
console.log(sum, errors[0], errors[49], new R(marker) === marker, new R(0) instanceof R);
"#;

/// A base class constructor runs frameless when constructed; its plain calls keep taking a
/// frame, whose call raises the TypeError, however often the class was constructed first.
#[test]
fn warmed_class_constructor_still_rejects_calls_without_new() {
    let node = observe_node_source(WARMED_CLASS_CONSTRUCTOR_STILL_REJECTS_CALLS_WITHOUT_NEW_SOURCE);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    assert_eq!(
        String::from_utf8_lossy(&node.stdout).trim(),
        "1275 TypeError TypeError true true"
    );
    let quench = observe_source(WARMED_CLASS_CONSTRUCTOR_STILL_REJECTS_CALLS_WITHOUT_NEW_SOURCE);
    assert_eq!(quench.outcome(), Verdict::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout);
}

const STRICT_CALL_FOLLOWED_BY_RETURN_OF_ANOTHER_REGISTER_MATCHES_NODE_SOURCE: &str = r#"
function g(a, b, c, x) { return arguments.length + 90; }
function p1(x) {
  "use strict";
  g(1, 2, 3, x);
  return x;
}
console.log(p1(7));
"#;

#[test]
fn strict_call_followed_by_return_of_another_register_matches_node() {
    let node =
        observe_node_source(STRICT_CALL_FOLLOWED_BY_RETURN_OF_ANOTHER_REGISTER_MATCHES_NODE_SOURCE);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench =
        observe_source(STRICT_CALL_FOLLOWED_BY_RETURN_OF_ANOTHER_REGISTER_MATCHES_NODE_SOURCE);
    assert_eq!(
        quench.outcome(),
        Verdict::Pass,
        "Quench failed: {:?}",
        quench.worker
    );
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
    assert_eq!(node.stdout, b"7\n");
}
// `Array(...)` makes the closure-holding activation a frame between its `arguments`
// reads, and `peek.caller` reads the frame stack from a frameless caller.
regression!(warmed_frameless_calls_keep_arguments_and_legacy_caller_like_node);
// A closure-holding function with fixed parameters before a rest list runs as a
// frameless environment activation once warm; calls passing fewer values than its
// fixed parameters gather an empty rest list (they panicked before cbaf372c1).
regression!(warmed_environment_rest_calls_with_fewer_values_than_parameters_match_node);
// A parsed server request enters JavaScript once: it makes the request and response,
// publishes `http.server.request.start` to a subscriber snapshot with Node's message
// order and the channel name, then emits `request` on the server.
regression!(server_request_start_publishes_and_emits_like_node);
// A subscriber's throw neither ends `publish` nor the server's request start: Node
// reports it as an uncaught exception on the next tick and runs the other subscribers.
regression!(diagnostics_subscriber_throws_are_uncaught_on_the_next_tick_like_node);

const DEEP_NAMED_CALLS_RAISE_CATCHABLE_RANGE_ERROR_AND_RECOVER_SOURCE: &str = r#"
function Box() {}
Box.prototype.walk = function (n, acc) {
  if (n === 0) return acc;
  return this.walk(n - 1, acc + 1);
};
let caught = false;
try {
  new Box().walk(__GUEST_DEPTH__, 0);
} catch (error) {
  caught = error instanceof RangeError && error.message === "Maximum call stack size exceeded";
}
if (!caught) throw new Error("deep call did not throw the stack RangeError");
if (new Box().walk(2, 0) !== 2) throw new Error("runtime did not recover after deep call");
"#;

#[test]
fn deep_named_calls_raise_catchable_range_error_and_recover() {
    // Exercise the actual shared resource boundary, not a depth below its limit.
    let source = DEEP_NAMED_CALLS_RAISE_CATCHABLE_RANGE_ERROR_AND_RECOVER_SOURCE.replace(
        "__GUEST_DEPTH__",
        &(quench_stack::MAX_GUEST_CALL_DEPTH + 1).to_string(),
    );
    let observation = observe_source(&source);
    assert_eq!(
        observation.outcome(),
        Verdict::Pass,
        "deep recursion policy failed: {:?}",
        observation.worker
    );
}

#[test]
fn idle_task_combinator_finishes_on_the_shared_worker() {
    let observation = observe_source(include_str!("../../../tests/lanes/idle-task-run.js"));
    assert_eq!(
        observation.outcome(),
        Verdict::Pass,
        "idle task combinator failed: {:?}",
        observation.worker
    );
}
// V8's CallPrinter: names, property chains, computed keys, sequences, operators,
// literals, nested calls and constructions, optional chains and private fields.
regression!(non_callable_calls_name_their_callee_like_node);
// A context's script-scope `let` is reachable only through the realm while its code
// runs; collections inside that code must keep it alive.
regression!(vm_context_lexicals_survive_collection_and_prototypes_end_in_the_context);
regression!(primitive_number_reads_follow_the_running_realm);
// Resolving a promise with an intrinsic promise takes one extra job; the species lookup
// `then` performs stays observable (getter order and throws), as in Node.
regression!(promise_resolution_with_promises_keeps_job_order_and_species_reads);

const PROMISE_JOBS_ISOLATE_ASYNC_LOCAL_STORAGE_AND_KEEP_ORDER_LIKE_NODE_SOURCE: &str = r#"
const { AsyncLocalStorage, executionAsyncId, triggerAsyncId } = require('async_hooks');
const out = [];
const ids = () => executionAsyncId() + '/' + triggerAsyncId();
process.on('unhandledRejection', (reason) => out.push('unhandled ' + (reason && reason.message)));
const p = Promise.resolve(1);
p.then(() => out.push('t1 ' + ids()));
queueMicrotask(() => out.push('q1'));
(async () => { out.push('a0'); await null; out.push('a1 ' + ids()); await p; out.push('a2'); })();
p.then(() => { out.push('t2'); throw new Error('thrown'); }).catch((e) => out.push('caught ' + e.message));
p.then(() => { throw new Error('nobody'); });
Promise.reject(new Error('rejected')).then(() => out.push('never'));
let als;
p.then(() => {
  als = new AsyncLocalStorage();
  out.push('e0 ' + als.getStore());
  als.enterWith('E');
  out.push('e1 ' + als.getStore());
  Promise.resolve().then(() => out.push('e-inner ' + als.getStore()));
});
p.then(() => out.push('after-e ' + als.getStore()));
queueMicrotask(() => { out.push('q2 ' + als.getStore()); als.enterWith('Q'); });
p.then(() => out.push('after-q ' + als.getStore()));
p.then(() => als.run('R', () => p.then(() => { out.push('run ' + als.getStore()); als.enterWith('R2'); }).then(() => out.push('run2 ' + als.getStore()))));
p.then(() => out.push('last ' + als.getStore()));
setTimeout(() => { out.push('timer ' + als.getStore()); console.log(out.join('\n')); }, 10);
"#;

/// Promise jobs that capture no store and no resource run in a fresh, empty context: job order
/// across `then`, `await` and `queueMicrotask`, execution ids, thrown handlers, unhandled
/// rejections, and an `enterWith` inside a job, which reaches the job's own continuations and
/// no later job, as Node's do.
#[test]
fn promise_jobs_isolate_async_local_storage_and_keep_order_like_node() {
    let source = PROMISE_JOBS_ISOLATE_ASYNC_LOCAL_STORAGE_AND_KEEP_ORDER_LIKE_NODE_SOURCE;
    run_regression(source);
}
// ToBigInt and the BigInt constructor name the value they reject as V8 does, and a call
// of a Wasm export converts its arguments in order, once each, through the same
// conversions (i64 arguments are BigInts).
regression!(bigint_conversions_and_wasm_export_calls_report_like_node);

// `TypedArray.prototype.set` between integer kinds of other types converts on the bytes:
// each integer keeps its low bytes, extended by its sign, and Uint8Clamped still clamps.
regression!(integer_typed_array_set_across_kinds_matches_node);

// A shape describes named fields. Dense and sparse keys can change without a shape transition.
regression!(for_in_rechecks_indexed_storage_on_the_same_shape);
