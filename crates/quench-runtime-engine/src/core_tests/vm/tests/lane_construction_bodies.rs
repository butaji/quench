//! VM regressions: lane construction bodies.

use super::*;

/// The `source` text of `hot_bodies_construct_forwarding_classes_from_nested_calls`.
const HOT_BODIES_CONSTRUCT_FORWARDING_CLASSES_FROM_NESTED_CALLS_SOURCE: &str = r#"
      var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
      var V = Class.create();
      V.prototype = {
        initialize: function (x, y, z) { this.x = x; this.y = y; this.z = z; },
        cross: function (w) { return new V(this.y * w.z - this.z * w.y, this.z * w.x - this.x * w.z, this.x * w.y - this.y * w.x); },
        dot: function (w) { return this.x * w.x + this.y * w.y + this.z * w.z; }
      };
      function shade(a, b) { var c = a.cross(b); var d = c.cross(a); return c.dot(b) + d.dot(a); }
      function trace(n) {
        var s = 0;
        for (var i = 0; i < n; i++) { s += shade(new V(i, 2, 3), new V(1, i, 5)); }
        return s;
      }
      var r = 0;
      for (var k = 0; k < 40; k++) { r += trace(200); }
      print(r);
    "#;

#[test]
fn hot_bodies_construct_forwarding_classes_from_nested_calls() {
    // A hot function builds vectors through a forwarding constructor while its own callers
    // are native: the construction resolves its target and keeps the forwarded fields.
    let source = HOT_BODIES_CONSTRUCT_FORWARDING_CLASSES_FROM_NESTED_CALLS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "hot-forwarding-construct.js").unwrap();
    vm.execute(&program).unwrap();
    let mut expected = 0i64;
    for i in 0..200i64 {
        let (a, b) = ((i, 2, 3), (1, i, 5));
        let cross = |p: (i64, i64, i64), q: (i64, i64, i64)| {
            (
                p.1 * q.2 - p.2 * q.1,
                p.2 * q.0 - p.0 * q.2,
                p.0 * q.1 - p.1 * q.0,
            )
        };
        let dot = |p: (i64, i64, i64), q: (i64, i64, i64)| p.0 * q.0 + p.1 * q.1 + p.2 * q.2;
        let c = cross(a, b);
        let d = cross(c, a);
        expected += dot(c, b) + dot(d, a);
    }
    assert_eq!(output.borrow().as_slice(), [(expected * 40).to_string()]);
}

#[test]
fn lane_bodies_construct_by_activation() {
    // A lane body's `new` whose constructor does more than store fields (an array literal,
    // a nested construction and call, a returned object) runs the constructor's activation
    // (`dispatch_fast::body_construct_helper`); a planned one and a returned one by the plan.
    let source = r#"
     (function () {
      function OC() { this.elms = []; }
      OC.prototype.add = function (e) { this.elms.push(e); };
      OC.prototype.size = function () { return this.elms.length; };
      function V(n) { this.n = n; this.cs = new OC(); this.cs.add(n); }
      function R(x) { this.x = x; if (x > 5) return { x: -x }; }
      function P(a, b) { this.a = a; this.b = b; }
      function make(i) { return new P(i, i + 1); }
      function f(i) {
        var a = new OC(); a.add(i); a.add(i + 1);
        var v = new V(i);
        var r = new R(i % 9);
        var p = make(i);
        return a.size() + v.cs.size() + v.n + r.x + p.b;
      }
      let t = 0; for (let i = 0; i < 40000; i++) t = (t + f(i)) | 0;
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1600093342.0));
}

#[test]
fn lane_bodies_allocate_literals() {
    // A lane body allocates `{}` and `[]` (`compiled::compiled_new_object`, `new_array_in_lane`)
    // across many collections, and the objects it fills read as the interpreter's.
    let source = r#"
     (function () {
      function OC() { this.elms = []; }
      OC.prototype.add = function (e) { this.elms.push(e); };
      function pair(a) { var o = {}; o.a = a; o.list = []; o.list.push(a); return o; }
      function f(i) { var c = new OC(); c.add(i); c.add(pair(i)); return c.elms.length + c.elms[1].a + c.elms[1].list.length; }
      let t = 0; for (let i = 0; i < 200000; i++) t = (t + f(i)) | 0;
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(-1474336480.0));
}

#[test]
fn lane_bodies_construct_empty_arrays() {
    // `new Array()` of the realm's `Array` in a lane body is an empty array
    // (`dispatch_fast::body_construct_helper`); a function named `Array` constructs as itself,
    // and a constructor only lane bodies construct gets a body of its own.
    let source = r#"
     (function () {
      function OC() { this.elms = new Array(); }
      OC.prototype.add = function (e) { this.elms.push(e); };
      OC.prototype.size = function () { return this.elms.length; };
      function shadowed() { function Array() { this.mine = 7; } return new Array().mine; }
      function f(i) { var a = new OC(); a.add(i); a.add(i); var b = new OC(); b.add(a.size()); return a.size() + b.elms[0] + shadowed() + (a.elms instanceof Array ? 1 : 0); }
      let t = 0; for (let i = 0; i < 60000; i++) t = (t + f(i)) | 0;
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(720000.0));
}

#[test]
fn lane_bodies_add_properties_at_feedback_stores() {
    // A store a previous body left at adds its property (`compiled::field_add_in_lane`): to
    // `this`, whose shape the body reads again, and to a fresh object, and the fields read
    // back past the shape change as the interpreter's.
    let source = r#"
     (function () {
      function V(n) { this.n = n; this.list = new Array(); this.mark = 0; }
      V.prototype.tag = function (i) {
        if (i % 3 === 0) this.extra = i;
        var o = {}; o.a = this.n; o.b = i; o.c = this.mark;
        this.mark = this.mark + 1;
        return o.a + o.b + o.c + (this.extra === undefined ? 0 : this.extra) + this.list.length;
      };
      let t = 0;
      for (let r = 0; r < 3000; r++) { const v = new V(r); for (let i = 0; i < 8; i++) t = (t + v.tag(i)) | 0; }
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(36219000.0));
}

#[test]
fn lane_bodies_run_the_staged_add_row_until_a_prototype_gains_a_setter() {
    // An adding store of a constructor runs `staged::add`'s row in the lane body, holding the
    // prototype chain's proof as a Stable fact; a setter installed late retires it, and the
    // stores then reach the setter as the interpreter's do.
    let source = r#"
     (function () {
      var hits = 0;
      function W(n) { this.n = n; this.m = n + 1; this.k = n * 2; }
      let t = 0;
      for (let r = 0; r < 6000; r++) {
        if (r === 4000) Object.defineProperty(W.prototype, 'm', { set(v) { hits += v; }, get() { return 5; }, configurable: true });
        const w = new W(r & 15);
        t = (t + w.n + w.m + w.k + hits) | 0;
      }
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert!(run.outcome.answer.is_some());
}
