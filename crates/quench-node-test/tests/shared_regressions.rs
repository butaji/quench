//! Complex guest regressions not owned by the upstream conformance suites.

mod support;

use quench_harness::verdict::Verdict;
use support::{matches_node as run_regression, observe_source};

#[macro_use]
#[path = "support/fixture.rs"]
mod fixture;
regression!(strict_assert_aliases_preserve_identity_and_strict_comparison);
// A lane read of a global name whose site cached the binding must raise once the global
// object's property is deleted, as the binding's [[Get]] on an absent name does
// (7c042285b): Node's global object reaches the miss path the runtime CLI's does not.
regression!(deleted_global_read_in_a_warmed_function_raises_reference_error);
// A base class constructor runs frameless when constructed; its plain calls keep taking a
// frame, whose call raises the TypeError, however often the class was constructed first.
regression!(warmed_class_constructor_still_rejects_calls_without_new);
regression!(strict_call_followed_by_return_of_another_register_matches_node);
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
regression!(buffer_keys_and_typed_array_getters_belong_to_each_realm);
// Resolving a promise with an intrinsic promise takes one extra job; the species lookup
// `then` performs stays observable (getter order and throws), as in Node.
regression!(promise_resolution_with_promises_keeps_job_order_and_species_reads);

// Promise jobs that capture no store and no resource run in a fresh, empty context: job order
// across `then`, `await` and `queueMicrotask`, execution ids, thrown handlers, unhandled
// rejections, and an `enterWith` inside a job, which reaches the job's own continuations and
// no later job, as Node's do.
regression!(promise_jobs_isolate_async_local_storage_and_keep_order_like_node);
// ToBigInt and the BigInt constructor name the value they reject as V8 does, and a call
// of a Wasm export converts its arguments in order, once each, through the same
// conversions (i64 arguments are BigInts).
regression!(bigint_conversions_and_wasm_export_calls_report_like_node);

// `TypedArray.prototype.set` between integer kinds of other types converts on the bytes:
// each integer keeps its low bytes, extended by its sign, and Uint8Clamped still clamps.
regression!(integer_typed_array_set_across_kinds_matches_node);

// A shape describes named fields. Dense and sparse keys can change without a shape transition.
regression!(for_in_rechecks_indexed_storage_on_the_same_shape);
