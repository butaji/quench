//! VM regressions: lane leaf calls.

use super::*;

#[test]
fn lane_leaf_calls_follow_callee_redefinition() {
    // A site that called leaves (`CallEntry::Leaf`, `CallEntry::ContextLeaf`) and meets another
    // callee calls it, whatever it captures (expected values from Node).
    let source = r#"
      var f = function (x) { return (x + 1) | 0; };
      function gl(x) { return x * 2; }
      var counter = (function () { var c = 0; return function () { c = (c + 1) | 0; return c; }; })();
      function run(n) {
        var acc = 0;
        for (var i = 0; i < n; i++) {
          acc = (f(acc) + gl(1) + counter()) | 0;
          if (i === 3000) {
            f = function (x) { return (x + 2) | 0; };
            gl = function (x) { return x * 3; };
            counter = (function () { var c = 100; return function () { c = (c + 2) | 0; return c; }; })();
          }
        }
        return acc;
      }
      print(run(6000));
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-redefinition.js").0,
        ["13825399"]
    );
}

#[test]
fn lane_leaf_calls_that_throw_keep_their_frames() {
    // A leaf's record that leaves the lane makes the leaf an activation first
    // (`materialize_leaf_in_lane`), so its error's stack holds its frame, and a `valueOf` it
    // reaches runs above it (expected frames from Node).
    let source = r#"
      function getV(o) { return o.v; }
      function add(a, b) { return a + b; }
      function frames(e) {
        return e.stack.split("\n").slice(1, 3).map(function (l) { return l.trim().split(" ")[1].split(".").pop(); }).join(",");
      }
      function run(n) {
        var s = 0;
        for (var i = 0; i < n; i++) s = (s + getV({ v: i })) | 0;
        try { getV(undefined); } catch (e) { print(e.constructor.name + " " + frames(e)); }
        var bad = { valueOf: function () { throw new Error("boom"); } };
        for (var j = 0; j < n; j++) s = (s + add(j, 1)) | 0;
        try { add(1, bad); } catch (e) { print(e.message + " " + frames(e)); }
        return s;
      }
      print(run(3000));
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-throws.js").0,
        ["TypeError getV,run", "boom valueOf,add", "9000000"]
    );
}

#[test]
fn lane_leaf_calls_reach_the_recursion_limit_as_activations() {
    // A leaf call takes the room its activation would (`activation_room_in_lane`), so recursion
    // through leaf calls overflows as it would without them, and recovers.
    let source = r#"
      function leafInc(x) { return (x + 1) | 0; }
      function rec(n) { return n === 0 ? 0 : (leafInc(n) + rec(n - 1)) | 0; }
      function run() {
        for (var i = 0; i < 3000; i++) rec(10);
        try { rec(1e7); return "no error"; } catch (e) { return (e instanceof RangeError) + " " + rec(100); }
      }
      print(run());
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-recursion.js").0,
        ["true 5150"]
    );
}

#[test]
fn lane_leaf_calls_keep_legacy_caller_and_arguments() {
    // A sloppy leaf reading its own `caller`, or its caller's `arguments`, sees the frames a
    // call without leaves would have (expected values from Node).
    let source = r#"
      function who() { return who.caller === viaWho; }
      function viaWho(a) { return who(); }
      function peek() { return outer.arguments.length + ":" + outer.arguments[1]; }
      function outer(a) { return peek(); }
      function run() {
        var ok = 0, last = "";
        for (var i = 0; i < 3000; i++) { if (viaWho(i)) ok++; last = outer(i, "x" + i, 3); }
        return ok + " " + last;
      }
      print(run());
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-legacy.js").0,
        ["3000 3:x2999"]
    );
}

#[test]
fn lane_leaf_calls_bind_receivers_as_activations() {
    // A leaf method reads its receiver's field; a sloppy leaf binds the global object for a
    // missing receiver and a strict one `undefined` (expected values from Node).
    let source = r#"
      function C() { this.n = 2; }
      C.prototype.m = function (x) { return (x + this.n) | 0; };
      function sloppyThis() { return this === globalThis; }
      function strictThis() { "use strict"; return this; }
      function run() {
        var o = new C(), s = 0, t = 0, u = 0;
        for (var i = 0; i < 3000; i++) { s = o.m(s); if (sloppyThis()) t++; if (strictThis() === undefined) u++; }
        var m = o.m;
        return s + " " + t + " " + u + " " + m(1);
      }
      print(run());
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-receivers.js").0,
        ["6000 3000 3000 0"]
    );
}

#[test]
fn lane_leaf_calls_make_operations_in_place_as_activations() {
    // A leaf's operation made in place (`in_place_in_lane`: a `valueOf` a binary reaches, a
    // proxy's read) makes the leaf an activation first, from an activation or from the
    // frame, so the guest code runs above the leaf's frame (expected values from Node).
    let source = r#"
      function sum3(a, b) { var t = a + b; return t * 2; }
      function rd(o) { var v = o.k; return v + 1; }
      var log = [];
      var obj = { valueOf: function () { log.push(new Error().stack.split("\n")[2].trim().split(" ")[1]); return 5; } };
      var prox = new Proxy({}, { get: function (t, k) { log.push("get " + String(k)); return 7; } });
      function inner(n) {
        var s = 0;
        for (var i = 0; i < n; i++) s = (s + sum3(i, 1) + rd({ k: i })) | 0;
        return (s + sum3(obj, 1) + rd(prox)) | 0;
      }
      function outer() { return inner(3000); }
      var top = 0;
      for (var i = 0; i < 3000; i++) top = (top + sum3(i, 2) + rd({ k: 1 })) | 0;
      top = (top + sum3(obj, 2) + rd(prox)) | 0;
      print(outer() + " " + top + " " + log.join(","));
    "#;
    assert_eq!(
        leaf_call_output(source, "leaf-in-place.js").0,
        ["13504520 9015022 sum3,get k,sum3,get k"]
    );
}

#[test]
fn lane_leaf_call_sites_meeting_other_callees_call_each() {
    // A site whose callee was a leaf calls a plain activation, the other leaf form, a read
    // body and a native in turn as their own forms would (expected values from Node).
    let source = r#"
      function A(n) { this.n = n; } A.prototype.f = function (x) { return (x + 1) | 0; };
      function B(n) { this.n = n; } B.prototype.f = function (x) { return (x + this.n) | 0; };
      function C(n) { this.n = n; } C.prototype.f = function (x) { var s = 0; for (var k = 0; k < 3; k++) s += x; return s | 0; };
      function D(n) { this.n = n; } D.prototype.f = function () { return this.n; };
      function E(n) { this.n = n; } E.prototype.f = Math.abs;
      var objects = [new A(1), new B(2), new C(3), new D(4), new E(5)];
      function run() {
        var acc = 0;
        for (var i = 0; i < 5000; i++) acc = (acc + objects[i % 5].f(i & 15)) | 0;
        return acc;
      }
      print(run());
    "#;
    assert_eq!(leaf_call_output(source, "leaf-polymorphic.js").0, ["51944"]);
}

/// The `source` text of `lane_leaf_calls_store_fields_as_activations`.
const LANE_LEAF_CALLS_STORE_FIELDS_AS_ACTIVATIONS_SOURCE: &str = r#"
      function frames(e) {
        return e.stack.split("\n").slice(1, 3).map(function (l) { return l.trim().split(" ")[1].split(".").pop(); }).join(",");
      }
      function setV(o, x) { o.v = x; }
      function C() { this.v = 0; }
      C.prototype.set = function (x) { this.v = x; };
      function strictSet(o, x) { "use strict"; o.v = x; }
      var log = [];
      function run(n) {
        var a = { v: 0 }, c = new C(), s = 0;
        for (var i = 0; i < n; i++) { setV(a, i); c.set(i); strictSet(a, i); s = (s + a.v + c.v) | 0; }
        // A setter reached from a leaf's store runs above the leaf.
        var acc = { set v(x) { log.push("set " + x); if (x === 2) throw new Error("in setter"); } };
        for (var j = 0; j < 3; j++) {
          try { setV(acc, j); } catch (e) { log.push(e.message + " " + frames(e)); }
        }
        // An accessor defined on a warmed receiver after warm-up.
        Object.defineProperty(c, "v", { set: function (x) { log.push("c.v=" + x); }, get: function () { return -1; } });
        c.set(7);
        // A frozen and a non-writable target: sloppy stores do nothing, strict ones throw.
        var frozen = Object.freeze({ v: 1 });
        setV(frozen, 9);
        log.push("frozen " + frozen.v);
        try { strictSet(frozen, 9); } catch (e) { log.push(e.constructor.name + " " + frames(e)); }
        var fixed = {}; Object.defineProperty(fixed, "v", { value: 5, writable: false });
        setV(fixed, 6);
        try { strictSet(fixed, 6); } catch (e) { log.push(e.constructor.name + " " + fixed.v); }
        // A proxy's trap sees the store and its receiver.
        var p = new Proxy({}, { set: function (t, k, v, r) { log.push("trap " + k + "=" + v + " " + (r === p)); t[k] = v; return true; } });
        setV(p, 3);
        // A store to undefined throws from the leaf.
        try { setV(undefined, 1); } catch (e) { log.push(e.constructor.name + " " + frames(e)); }
        return s;
      }
      print(run(3000));
      print(log.join("|"));
    "#;

#[test]
fn lane_leaf_calls_store_fields_as_activations() {
    // A leaf's field store (`SetField`, `SetThisField`) past its caches makes the leaf an
    // activation first (`lane_set_field_in_place`): a setter runs above it, a frozen or
    // non-writable target ignores a sloppy store and throws for a strict one, a proxy's trap
    // sees its receiver, an accessor defined after warm-up runs, and a store to `undefined`
    // throws from the leaf's frame (expected values from Node).
    let source = LANE_LEAF_CALLS_STORE_FIELDS_AS_ACTIVATIONS_SOURCE;
    assert_eq!(
        leaf_call_output(source, "leaf-stores.js").0,
        [
            "8997000",
            "set 0|set 1|set 2|in setter set,setV|c.v=7|frozen 1|TypeError strictSet,run|TypeError 5|trap v=3 true|TypeError setV,run"
        ]
    );
}

/// The program source of `lane_leaf_calls_read_globals_as_they_change`.
const LANE_LEAF_CALLS_READ_GLOBALS_AS_THEY_CHANGE_SOURCE: &str = r#"
      function frames(e) {
        return e.stack.split("\n").slice(1, 3).map(function (l) { return l.trim().split(" ")[1].split(".").pop(); }).join(",");
      }
      var K = 3;
      globalThis.G = 4;
      function readK(x) { return (x + K) | 0; }
      function readG(x) { return (x + G) | 0; }
      var log = [];
      function run(n) {
        var s = 0;
        for (var i = 0; i < n; i++) s = (readK(s) + readG(i)) | 0;
        log.push(s);
        K = 10;
        log.push(readK(0));
        delete globalThis.G;
        try { readG(1); } catch (e) { log.push(e.constructor.name + " " + frames(e)); }
        globalThis.G = 20;
        log.push(readG(1));
        Object.defineProperty(globalThis, "G", { get: function () { log.push("get G"); return 30; }, configurable: true });
        log.push(readG(1));
        Object.defineProperty(globalThis, "G", { get: function () { throw new Error("getter"); }, configurable: true });
        try { readG(1); } catch (e) { log.push(e.message + " " + frames(e)); }
        for (var j = 0; j < n; j++) s = (s + readK(j)) | 0;
        return s;
      }
      print(run(3000));
      print(log.join("|"));
    "#;

#[test]
fn lane_leaf_calls_read_globals_as_they_change() {
    // A leaf's global name load (`LoadName`) reads the global as it is at each call: redefined,
    // deleted (a ReferenceError from the leaf's frame), turned into a getter, which runs above
    // the leaf, after warm-up (expected values from Node).
    let source = LANE_LEAF_CALLS_READ_GLOBALS_AS_THEY_CHANGE_SOURCE;
    assert_eq!(
        leaf_call_output(source, "leaf-globals.js").0,
        [
            "9048000",
            "4519500|10|ReferenceError readG,run|21|get G|31|getter get,readG"
        ]
    );
}

/// The `source` text of `lane_leaf_calls_return_field_reads_as_activations`.
const LANE_LEAF_CALLS_RETURN_FIELD_READS_AS_ACTIVATIONS_SOURCE: &str = r#"
      function frames(e) {
        return e.stack.split("\n").slice(1, 3).map(function (l) { return l.trim().split(" ")[1].split(".").pop(); }).join(",");
      }
      var Direction = { FORWARD: 1, BACKWARD: 2 };
      function Pair(a, b) { this.a = a; this.b = b; this.direction = Direction.FORWARD; }
      Pair.prototype.input = function () { return (this.direction == Direction.FORWARD) ? this.a : this.b; };
      function pick(o, f) { return f ? o.a : o.b; }
      var log = [];
      function run(n) {
        var p = new Pair(1, 2), q = new Pair(3, 4), s = 0;
        q.direction = Direction.BACKWARD;
        for (var i = 0; i < n; i++) s = (s + p.input() + q.input() + pick(p, i & 1) + pick({ a: 5, b: 6 }, i & 1)) | 0;
        log.push(s);
        // A getter met by a leaf's returning read after warm-up runs above the leaf.
        var g = { b: 0 };
        Object.defineProperty(g, "a", { get: function () { log.push("get a"); return 9; } });
        log.push(pick(g, 1));
        var bad = { get a() { throw new Error("getter"); } };
        try { pick(bad, 1); } catch (e) { log.push(e.message + " " + frames(e)); }
        // A proxy's trap sees the read.
        var prox = new Proxy({}, { get: function (t, k) { log.push("trap " + String(k)); return 11; } });
        log.push(pick(prox, 0));
        // An accessor added to the prototype after warm-up shadows nothing own, so own reads stay.
        Object.defineProperty(Pair.prototype, "c", { get: function () { return 0; } });
        log.push(p.input());
        // A changed global shape and a redefined global the leaf reads.
        Direction = { FORWARD: 2, BACKWARD: 1 };
        log.push(p.input(), q.input());
        try { pick(undefined, 1); } catch (e) { log.push(e.constructor.name + " " + frames(e)); }
        return s;
      }
      print(run(3000));
      print(log.join("|"));
    "#;

#[test]
fn lane_leaf_calls_return_field_reads_as_activations() {
    // A leaf's returning field read (`returning_miss`) keeps its leaf form through every kind
    // its site takes, and a getter, a proxy or a throw it meets after warm-up makes the leaf an
    // activation first (expected values from Node).
    let source = LANE_LEAF_CALLS_RETURN_FIELD_READS_AS_ACTIVATIONS_SOURCE;
    assert_eq!(
        leaf_call_output(source, "leaf-returning-reads.js").0,
        [
            "36000",
            "36000|get a|9|getter get,pick|trap b|11|1|2|3|TypeError pick,run"
        ]
    );
}
