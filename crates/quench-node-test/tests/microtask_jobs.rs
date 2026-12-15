//! Microtask and Promise job order, each fixture compared with Node.

mod support;

use support::matches_node;

/// `queueMicrotask` takes Node's fast path (the callback is the microtask, with no
/// `AsyncResource`) while no store is visible and no hook is enabled, and its `AsyncResource`
/// path otherwise: execution ids, `this`, order with promise jobs, the validation error and
/// an `AsyncLocalStorage` store carried through the queue all match Node.
#[test]
fn queue_microtask_fast_path_and_resource_path_match_node() {
    matches_node(include_str!("fixtures/queue_microtask.js"));
}

/// Promise combinators and capabilities (`all`, `race`, `allSettled`, `any`, `withResolvers`,
/// subclasses, patched `resolve`/`then`, a `resolve` getter, a poisoned `Array.prototype.then`)
/// settle in Node's job order, whether the intrinsic fast paths or the general protocol runs.
#[test]
fn promise_combinators_keep_job_order_like_node() {
    matches_node(include_str!("fixtures/promise_combinators.js"));
}
