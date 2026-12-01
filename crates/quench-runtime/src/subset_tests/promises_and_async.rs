//! Language subset tests: promises and async.

use super::*;

/// A register read only by the catch handler stays live across an `await` that resumes by
/// throwing into it.
#[test]
fn awaited_rejections_reach_handlers_with_their_registers() {
    assert_eq!(
        output(
            "async function f() { var err = {}; try { await Promise.reject(err); } catch (e) { print(e === err); } } f();"
        ),
        ["true"]
    );
}

/// IteratorClose looks `return` up through a Proxy iterator's `get` trap.
#[test]
fn proxy_iterators_close_through_their_get_trap() {
    assert_eq!(
        output(
            "const log = []; const it = new Proxy({ next() { return { done: false, value: 1 }; } }, { get(t, k) { log.push(String(k)); return t[k]; } }); const [a] = { [Symbol.iterator]() { return it; } }; print(log.join());"
        ),
        ["next,return"]
    );
}

#[test]
fn proved_promise_species_follows_constructor_and_species_changes() {
    // `then` answers SpeciesConstructor from a proof of where `constructor` and `@@species`
    // were found (`PromiseSpeciesProof`); reassigning either, an own `constructor` and a
    // subclass each take the spec's reads again.
    let source = r#"
const log = [];
function chain(n) { let p = Promise.resolve(0); for (let i = 0; i < n; i++) p = p.then((v) => v + 1); return p; }
(async () => {
  log.push(await chain(50));
  const original = Promise.prototype.constructor;
  class Tracked extends Promise { constructor(f) { log.push("ctor"); super(f); } }
  Promise.prototype.constructor = Tracked;
  const t = Promise.resolve(1).then((v) => v);
  log.push(t instanceof Tracked);
  Promise.prototype.constructor = original;
  log.push(Promise.resolve(1).then((v) => v) instanceof Tracked);
  const species = Object.getOwnPropertyDescriptor(Promise, Symbol.species);
  Object.defineProperty(Promise, Symbol.species, { get() { log.push("species"); return Tracked; }, configurable: true });
  log.push(Promise.resolve(2).then((v) => v) instanceof Tracked);
  Object.defineProperty(Promise, Symbol.species, species);
  log.push(Promise.resolve(2).then((v) => v) instanceof Tracked);
  const own = Promise.resolve(3); own.constructor = Tracked;
  log.push(own.then((v) => v) instanceof Tracked);
  const sub = Tracked.resolve(4);
  log.push(sub.then((v) => v) instanceof Tracked);
  log.push(await chain(10));
  print(log.join(" "));
})();
"#;
    assert_eq!(
        output(source),
        ["50 ctor true false species ctor true false ctor true ctor ctor true 10"]
    );
}

/// The `source` text of `generators_resumed_in_place_keep_iteration_semantics`.
const GENERATORS_RESUMED_IN_PLACE_KEEP_ITERATION_SEMANTICS_SOURCE: &str = r#"
const out = [];
function* range(n) { for (let i = 0; i < n; i++) yield i; }
let s = 0; for (const v of range(1000)) s += v; out.push(s);
const g = range(3); out.push(JSON.stringify([g.next(), g.next(), g.next(), g.next(), g.next()]));
function* nested() { for (const a of range(3)) for (const b of range(2)) yield a * 10 + b; }
out.push([...nested()].join());
function* delegating() { yield 1; const r = yield* inner(); yield r; }
function* inner() { yield 2; yield 3; return 4; }
out.push([...delegating()].join());
function* thrower() { yield 1; throw new Error("boom"); }
try { for (const v of thrower()) out.push("t" + v); } catch (e) { out.push(e.message); }
const t = thrower(); t.next(); try { t.next(); } catch (e) { out.push("caught " + e.message); } out.push(JSON.stringify(t.next()));
function* withFinally() { try { yield 1; yield 2; } finally { out.push("finally"); } }
for (const v of withFinally()) { out.push("f" + v); break; }
function* selfCall() { yield 1; try { me.next(); } catch (e) { out.push(e.constructor.name); } yield 2; }
const me = selfCall(); out.push([...me].join());
function* counter() { let c = 0; const read = () => c; while (true) { c++; const got = yield read; if (got === "stop") return c; } }
const cg = counter(); const r1 = cg.next().value; cg.next(); cg.next(); out.push(r1(), JSON.stringify(cg.next("stop")));
function* args() { yield arguments.length; yield this === undefined || this === globalThis; }
out.push([...args(1, 2, 3)].join());
function* withScope() { const o = { x: 7 }; with (o) { yield x; x = 8; yield x; } }
out.push([...withScope()].join());
let deep = 0; function* rec(n) { if (n > 0) yield* rec(n - 1); yield n; } for (const v of rec(10)) deep += v; out.push(deep);
const objGen = { *[Symbol.iterator]() { yield* [5, 6]; } }; out.push([...objGen].join());
print(out.join(" "));
"#;

#[test]
fn generators_resumed_in_place_keep_iteration_semantics() {
    // A generator's `next()` from a frame or a lane iteration step resumes over its record or
    // as the native `next` (`Vm::resume_generator_step`), its `yield` and return completing the call: for-of,
    // explicit steps, nesting, delegation, throws, `finally` on an early exit, a re-entrant
    // step, closures over its locals, `arguments`, `with` and a resumed value.
    let source = GENERATORS_RESUMED_IN_PLACE_KEEP_ITERATION_SEMANTICS_SOURCE;
    assert_eq!(
        output(source),
        [
            "499500 [{\"value\":0,\"done\":false},{\"value\":1,\"done\":false},{\"value\":2,\"done\":false},{\"done\":true},{\"done\":true}] 0,1,10,11,20,21 1,2,3,4 t1 boom caught boom {\"done\":true} f1 finally TypeError 1,2 3 {\"value\":3,\"done\":true} 3,true 7,8 55 5,6"
        ]
    );
    let resumed = r#"
"use strict";
function* g(){ const x = yield 1; yield x * 2; }
const it = g(); const a = it.next(); const b = it.next(21); const c = it.next(); print(JSON.stringify([a, b, c]));
"#;
    assert_eq!(
        output(resumed),
        ["[{\"value\":1,\"done\":false},{\"value\":42,\"done\":false},{\"done\":true}]"]
    );
}

#[test]
fn for_of_steps_that_read_done_and_value_in_place_keep_iteration_semantics() {
    // A for-of step over a plain array writes its `done` and `value` registers itself
    // (`iterator_step_reads_miss`): arrays with holes, growing and shrinking under the loop,
    // `break` and `continue`, destructuring, typed arrays and strings, generators, a patched
    // `%ArrayIteratorPrototype%.next`, an own `Symbol.iterator`, a throw out of the body and
    // a binding that outlives the loop. Node 26 prints the same.
    let source = r#"
(function () {
const out = [];
function sum(xs) { let s = 0; for (const v of xs) s += v === undefined ? 100 : v; return s; }
const holes = [1, , 3]; holes.length = 5;
for (let r = 0; r < 300; r++) sum([1, 2, 3]);
out.push(sum([1, 2, 3]), sum(holes), sum([]), sum(new Int8Array([4, 5])), sum("12"));
const grow = [1, 2]; let n = 0; for (const v of grow) { if (grow.length < 6) grow.push(v * 10); n += v; } out.push(n, grow.join());
const shrink = [1, 2, 3, 4]; let m = 0; for (const v of shrink) { shrink.pop(); m += v; } out.push(m);
let b = 0; for (const v of [1, 2, 3, 4]) { if (v === 3) break; if (v === 1) continue; b += v; } out.push(b);
let d = ""; for (const [k, v] of [["a", 1], ["b", 2]]) d += k + v; out.push(d);
let e = ""; for (const [i, v] of ["x", "y"].entries()) e += i + v; out.push(e);
function* g() { yield 7; yield 8; } out.push(sum(g()));
const proto = Object.getPrototypeOf([][Symbol.iterator]()); const next = proto.next;
let calls = 0; proto.next = function () { calls++; return next.call(this); }; out.push(sum([1, 2]), calls); proto.next = next;
const custom = [1, 2]; custom[Symbol.iterator] = function* () { yield 40; }; out.push(sum(custom));
let thrown = ""; try { for (const v of [1, 2]) { throw new Error("t" + v); } } catch (x) { thrown = x.message; } out.push(thrown);
let last; for (last of [5, 6]) {} out.push(last);
print(out.join(" "));
})();
"#;
    assert_eq!(
        output(source),
        ["6 304 0 9 012 333 1,2,10,20,100,200 3 2 a1b2 0x1y 15 3 3 40 t1 6"]
    );
}

#[test]
fn async_calls_pushed_in_place_suspend_at_their_first_await_in_order() {
    // A plain call of an async body that may suspend is pushed in place by the general loop
    // (`Vm::try_settling_call`), and its first `await` suspends that frame into the
    // continuation its promise's reaction resumes while the caller continues with the
    // promise (`run_general_loop`'s `Await`): calls nested three deep, a call whose
    // caller logs before the callee resumes, a throw before and after the first await
    // into a `try`/`finally`, loops of awaited calls, recursion and an `arguments` read,
    // interleaved with plain reactions. Node 26 prints the same.
    let source = r#"
(function () {
const log = [];
async function leaf(x) { log.push("l" + x); const v = await x; log.push("L" + v); return v * 2; }
async function mid(x) { log.push("m" + x); const a = await leaf(x); log.push("M" + a); const b = await Promise.resolve(a + 1); return b; }
async function early(x) { if (x > 1) throw new Error("e" + x); await null; throw new Error("late" + x); }
async function guarded(x) { try { await early(x); } catch (e) { return "caught " + e.message; } finally { log.push("f" + x); } }
async function loop(n) { let s = 0; for (let i = 0; i < n; i++) s += await mid(i); return s; }
async function recurse(n) { if (n === 0) return 0; const r = await recurse(n - 1); return r + n; }
async function args() { const a = arguments.length; await 0; return a + arguments.length; }
function sync() { const p = mid(7); log.push("sync after mid"); return p; }
const runs = [mid(1), sync(), guarded(1), guarded(2), loop(5), recurse(20), args(1, 2, 3)];
Promise.resolve().then(() => log.push("t1")).then(() => log.push("t2")).then(() => log.push("t3")).then(() => log.push("t4"));
Promise.all(runs).then((values) => { print(values.join(" ") + " | " + log.join(",")); });
})();
"#;
    assert_eq!(
        output(source),
        [
            "3 15 caught late1 caught e2 25 210 6 | m1,l1,m7,l7,sync after mid,m0,l0,L1,L7,f2,L0,t1,M2,M14,f1,M0,t2,t3,m1,l1,t4,L1,M2,m2,l2,L2,M4,m3,l3,L3,M6,m4,l4,L4,M8"
        ]
    );
}

#[test]
fn awaits_a_resumed_frame_suspends_from_the_lane_keep_their_order_and_errors() {
    // A resumed async frame whose lane run stops at an `await` suspends without the general
    // loop when the awaited value converts without observing anything
    // (`Vm::stop_awaits_in_lane`): native promises and primitives, beside thenables, a `then`
    // getter, one that throws into a `try`, a subclass, a patched `constructor`, loops of
    // awaits and an async generator, interleaved with plain reactions. Node 26 prints the
    // same.
    let source = r#"
(function () {
const log = [];
async function a(tag, v) { log.push(tag + 0); const x = await v; log.push(tag + 1 + ":" + String(x)); const y = await x; log.push(tag + 2); return y; }
const thenable = { then(r) { log.push("then"); r("T"); } };
let getterRuns = 0; const viaGetter = { get then() { getterRuns++; return undefined; } };
const throwing = { get then() { throw new Error("boom"); } };
class P extends Promise {}
const patched = Promise.resolve("pc"); Object.defineProperty(patched, "constructor", { get() { log.push("ctor"); return Promise; } });
async function caught() { try { await Promise.reject(new Error("r")); } catch (e) { return "c:" + e.message; } }
async function caughtGetter() { try { await throwing; } catch (e) { return "g:" + e.message; } }
async function loop() { let s = 0; for (let i = 0; i < 50; i++) s += await i; for (let i = 0; i < 50; i++) s += await Promise.resolve(i); return s; }
async function* gen() { yield await Promise.resolve(1); yield 2; }
const runs = [a("p", Promise.resolve(1)), a("q", 2), a("t", thenable), a("g", viaGetter), a("s", P.resolve("sub")), a("c", patched), caught(), caughtGetter(), loop(), (async () => { const out = []; for await (const v of gen()) out.push(v); return out.join(); })()];
Promise.resolve().then(() => log.push("tick1")).then(() => log.push("tick2")).then(() => log.push("tick3"));
Promise.all(runs).then((values) => { print(values.map(String).join(" ") + " | " + log.join(",") + " | " + getterRuns); });
})();
"#;
    assert_eq!(
        output(source),
        [
            "1 2 T [object Object] sub pc c:r g:boom 2450 1,2 | p0,q0,t0,g0,s0,c0,ctor,p1:1,q1:2,then,g1:[object Object],c1:pc,tick1,p2,q2,t1:T,g2,c2,tick2,t2,s1:sub,tick3,s2 | 3"
        ]
    );
}
