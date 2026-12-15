//! Block scopes with closures, and class construction in a body.

use super::*;

/// A block scope per iteration (`CloneEnv`) with closures that capture its bindings, and a
/// binding in its temporal dead zone, run in the body: each closure sees its own iteration's copy.
#[test]
fn block_scopes_with_closures_run_in_a_body() {
    assert_bodies_never_leave(
        "function scopes(n) { let first, last; for (let j = 0; j < n; j++) { let c = j * 2; const g = function () { return c + j; }; if (j === 0) first = g; else last = g; } return (first ? first() : 0) + (last ? last() : 0); }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + scopes(k % 6)) | 0;
         print(t); print(scopes(4));",
    );
    let (interpreted, compiled, _) = run_both(
        "function tdz(n) { let s = 0; for (let i = 0; i < n; i++) { try { s = s + z; let z = 1; } catch (e) { s = s + 1; } } return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + tdz(k % 5)) | 0;
         print(t); print(tdz(3));",
    );
    assert_eq!(interpreted, compiled);
}

/// A class's construction (the constructor's own body, `crate::compiled::base_body`, heritage validation and a method
/// that reads `crate::compiled::base_body`) prints what the interpreter prints; the constructions leave their callers'
/// bodies (`Construct` of a class constructor is the interpreter's), so a caller whose every run
/// constructs never completes one and runs in the lane again (`verdict`).
#[test]
fn class_construction_and_super_print_what_the_interpreter_prints() {
    let run = assert_tier_agrees_after(
        &[],
        "class A { constructor(v) { this.v = v; } get() { return this.v; } }
         class B extends A { constructor(v) { crate::compiled::base_body(v + 1); this.w = 2; } get() { return crate::compiled::base_body.get() * this.w; } }
         function make(v) { return new B(v).get(); }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + make(k % 5)) | 0;
         print(t);
         try { class Bad extends 5 {} } catch (e) { print(e.constructor.name); }
         try { new (class C extends A { constructor() { this.x = 1; } })(); } catch (e) { print(e.constructor.name); }",
        Tier::BJit,
        Expect::ENGAGED,
    );
    let events = &run.events;
    assert!(
        events.count(Event::Entered) > 0 && events.count(Event::LeftAt) > 0,
        "no body left at a construction: {events:?}"
    );
    assert_eq!(
        events.count(Event::Returned),
        0,
        "a run completed past a construction the interpreter makes: {events:?}"
    );
}

