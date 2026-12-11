//! Body lowering of field and property access: field and property access.

use super::*;

/// A field read through the site's cache entry runs in the body.
#[test]
fn property_reads_run_in_a_body() {
    assert_bodies_never_leave(
        "function norm(p) { return p.x * p.x + p.y * p.y; }
         const pt = { x: 3, y: 4 }; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + norm(pt)) | 0;
         print(t);",
    );
}

/// An element read, and one replaced in place, run in the body; the array is a parameter, so its
/// register is a tagged frame slot the rows read.
#[test]
fn element_reads_and_stores_run_in_a_body() {
    assert_bodies_never_leave(
        "function fill(a, n) { let s = 0; for (let i = 0; i < n; i++) { a[i] = i * 2; s = s + a[i]; } return s; }
         const xs = [0, 0, 0, 0, 0, 0, 0, 0]; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + fill(xs, 8)) | 0;
         print(t); print(xs[7]);",
    );
}

/// A depth-0 capture read runs compiled: `drive`'s loop is a region with the closure inlined, whose
/// capture read is a row over the captures word the region reads, and nothing leaves.
#[test]
fn capture_reads_run_in_a_region() {
    let run = assert_tier_agrees_after(
        &[],
        "function make(k) { return function (x) { return x * k + 1; }; }
         function drive() { const f = make(3); let t = 0;
         for (let i = 0; i < 300; i++) t = (t + f(i)) | 0;
         return t; }
         print(drive());",
        Tier::BJit,
        Expect::ENGAGED,
    );
    assert_eq!(run.events.count(Event::OsrLeft), 0);
    assert_eq!(run.events.count(Event::LeftAt), 0);
    assert!(run.events.count(Event::OsrEntered) >= 1);
}

/// An array's `length` is read from its record in the body, at each test of the loop; the
/// interpreter's answer for an array with extras (an arguments object) or a non-array base is
/// the instruction's own, which a row leaves for.
#[test]
fn array_length_runs_in_a_body() {
    assert_bodies_never_leave(
        "function sum(a) { let s = 0; for (let i = 0; i < a.length; i++) s = s + a[i]; return s; }
         const xs = [1, 2, 3, 4, 5, 6, 7, 8]; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + sum(xs)) | 0;
         print(t); print(sum([])); print(sum([5]));",
    );
    let (interpreted, compiled, _) = run_both(
        "function n(a) { return a.length; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + n([k, 2])) | 0;
         print(t); print(n('hello')); print(n({ length: 4 })); print(n(function (a, b) {}));
         print((function () { return n(arguments); })(1, 2, 3));",
    );
    assert_eq!(interpreted, compiled);
}

/// A depth-0 capture's store runs in the body, into the slots the activation's capture word says
/// admit every direct store (the closure's environment is already in the remembered set); a read
/// after it sees the write, and the interpreter's counter agrees.
#[test]
fn capture_writes_run_in_a_body() {
    assert_bodies_never_leave(
        "function counter() { let n = 0; return function () { n = n + 1; return n; }; }
         function drive(next) { let t = 0;
         for (let k = 0; k < 300; k++) t = (t + next()) | 0;
         return t; }
         const next = counter(); print(drive(next)); print(next());",
    );
}

/// A field the receiver's prototype holds is read through the site's cache entry, which names the
/// holder: the receiver's shape and prototype link and the holder's shape are the entry's, and the
/// value is the holder's, read at each use, so a prototype whose field changes between runs reads
/// the new value in the body as in the interpreter.
#[test]
fn prototype_held_fields_run_in_a_body() {
    assert_bodies_never_leave(
        "const proto = { scale: 3 }; const o = Object.create(proto); o.x = 2;
         function area(p) { return p.x * p.scale; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + area(o)) | 0;
         print(t); proto.scale = 5; print(area(o));",
    );
}

/// A nested lookup (`a.b.c`, which the compiler fuses into one instruction over two cache sites)
/// is one row that reads the second entry's field of the object the first entry reads; a
/// third level is another row over the first's result.
#[test]
fn nested_field_chains_run_in_a_body() {
    assert_bodies_never_leave(
        "function deep(a) { return a.inner.x + a.inner.y + a.inner.core.z; }
         const o = { inner: { x: 3, y: 4, core: { z: 5 } } }; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + deep(o)) | 0;
         print(t);",
    );
}

/// An own data field's store runs through the site's cache entry (packed int32 slots here), under
/// the store gate and with no method cache naming the field; and the same stores on flat storage,
/// of doubles, print what the interpreter prints.
#[test]
fn property_writes_run_in_a_body() {
    assert_bodies_never_leave(
        "function bump(p, d) { p.x = p.x + d; p.y = p.y - d; return p.x + p.y; }
         const pt = { x: 1, y: 2 }; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + bump(pt, 1)) | 0;
         print(t); print(pt.x); print(pt.y);",
    );
    let (interpreted, compiled, _) = run_both(
        "function scale(o, f) { o.a = o.a * f; o.b = o.b + 1; o.c = o.c + 2; o.d = o.d * f; return o.b + o.c; }
         const q = { a: 1, b: 3, c: 4, d: 2 }; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + scale(q, 1.5)) | 0;
         print(t); print(q.a); print(q.d); print(scale({ a: 'x', b: 1, c: 2, d: 3 }, 2));",
    );
    assert_eq!(interpreted, compiled);
}

/// `this.x` reads and stores run in a method's body through the site entries, the receiver the
/// body's entry publishes to the payload; a method of a class reads its instance the same way.
#[test]
fn this_fields_run_in_a_method_body() {
    assert_bodies_never_leave(
        "const counter = { n: 0, step: 2, bump() { this.n = this.n + this.step; return this.n; } };
         class Acc { constructor(s) { this.total = 0; this.s = s; } add(x) { this.total = this.total + x * this.s; return this.total; } }
         const acc = new Acc(3); let t = 0;
         for (let k = 0; k < 300; k++) t = (t + counter.bump() + acc.add(k)) | 0;
         print(t); print(counter.n); print(acc.total);",
    );
}

/// A loop region stores an own field through a row and reads the field it just wrote from the
/// site's entry, not from the entry record's snapshot, which the store would stale; a capture store
/// in a closure's loop writes the activation's own slots. The output is the interpreter's.
#[test]
fn loop_regions_store_fields_and_captures_without_a_stale_snapshot() {
    let (interpreted, compiled, _) = run_both(
        "function fill(o, n) { for (let k = 0; k < n; k++) { o.count = o.count + 1; o.last = o.count + o.step; } return o.last; }
         const o = { count: 0, last: 0, step: 5 };
         print(fill(o, 600)); print(o.count); print(fill(o, 600)); print(o.last);
         function make() { let acc = 0; return function (n) { for (let k = 0; k < n; k++) { acc = (acc + k) | 0; } return acc; }; }
         const f = make(); print(f(500)); print(f(500));",
    );
    assert_eq!(interpreted, compiled);
}
