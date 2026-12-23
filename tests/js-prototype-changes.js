// A name a prototype lacks may be remembered; the memory ends when the name arrives, anywhere along the chain.
"use strict";
function same(got, want, what) { if (got !== want) throw new Error(what + ": got " + got + ", want " + want); }
const each = (f) => { let out = ""; for (let i = 0; i < 6; i++) { out += f(i) + " "; } return out.trim(); };
function P(v) { this.v = v; }
function thrown(f) { try { return f(); } catch (e) { return e.constructor.name; } }

const make = (v) => new P(v);
same(each((i) => make(i).v), "0 1 2 3 4 5", "plain");
let hits = 0;
Object.defineProperty(Object.prototype, "v", { set(x) { hits += x; }, get() { return "up"; }, configurable: true });
same(each((i) => make(i).v), "up up up up up up", "setter on Object.prototype");
same(hits, 15, "setter ran");
delete Object.prototype.v;
same(each((i) => make(i).v), "0 1 2 3 4 5", "setter gone");
Object.defineProperty(P.prototype, "v", { value: 7, writable: false, configurable: true });
same(each((i) => thrown(() => make(i).v)), Array(6).fill("TypeError").join(" "), "readonly on P.prototype");
delete P.prototype.v;
same(each((i) => make(i).v), "0 1 2 3 4 5", "readonly gone");

const read = (o) => o.late;
const kid = Object.create(Object.create(P.prototype));
same(each(() => read(kid)), Array(6).fill("undefined").join(" "), "absent");
Object.prototype.late = 1; same(each(() => read(kid)), "1 1 1 1 1 1", "arrives at the top");
P.prototype.late = 2; same(each(() => read(kid)), "2 2 2 2 2 2", "arrives nearer");
Object.getPrototypeOf(kid).late = 3; same(each(() => read(kid)), "3 3 3 3 3 3", "arrives nearest");
delete Object.getPrototypeOf(kid).late; same(read(kid), 2, "nearest gone");
delete P.prototype.late; same(read(kid), 1, "nearer gone");
delete Object.prototype.late; same(read(kid), undefined, "all gone");
Object.prototype.late = 4; same(read(kid), 4, "back again"); delete Object.prototype.late;

const big = {}; for (let i = 0; i < 100; i++) big["k" + i] = i;
const under = Object.create(big);
same(each(() => under.k200), Array(6).fill("undefined").join(" "), "absent in a large prototype");
big.k200 = "here"; same(under.k200, "here", "arrives in a large prototype");
const puts = (o, x) => { o.w = x; return Object.keys(o).join(); };
same(each(() => puts(Object.create(big), 1)), "w w w w w w", "added under a large prototype");
Object.defineProperty(big, "w", { value: 1, writable: false });
same(thrown(() => puts(Object.create(big), 1)), "TypeError", "readonly in a large prototype");

const other = { get z() { return "other"; } };
const mk = (p) => { const o = { a: 1 }; Object.setPrototypeOf(o, p); return o.z; };
same(each((i) => mk(i & 1 ? other : null)), "undefined other undefined other undefined other", "prototype differs");

function Q3(v) { this.d = v; } Q3.prototype = { d: 0, get e() { return 1; } };
const q3 = (i) => { const o = new Q3(i); return Object.keys(o).join() + o.d + Q3.prototype.d; };
same(each(q3), "d00 d10 d20 d30 d40 d50", "a default on the prototype");
Object.defineProperty(Q3.prototype, "d", { writable: false }); same(each((i) => thrown(() => q3(i))), Array(6).fill("TypeError").join(" "), "the default made readonly");
Object.defineProperty(Q3.prototype, "d", { writable: true }); same(q3(7), "d70", "and writable");
Object.freeze(Q3.prototype); same(thrown(() => q3(1)), "TypeError", "and frozen");
Q3.prototype = { set d(x) { Object.defineProperty(this, "d", { value: "set" + x, configurable: true }); } }; same(new Q3(1).d, "set1", "and a setter");

const log = []; const trap = () => new Proxy({}, { set(o, k) { log.push(k); return true; }, get: (o, k) => "trap" });
const tops = [() => Object.create(null), trap, () => Object.create(trap()), () => Object.create(null), () => []];
same(each((i) => { const o = Object.create(tops[i % 5]()); return o.w + puts(o, 1); }), "undefinedw trap trap undefinedw undefinedw undefinedw", "a proxy prototype is never taken for a plain one");
same(log.join(), "w,w", "its traps ran");

const lit = (i) => ({ a: i, b: i + 1, a: i + 2, 3: i, __proto__: other, c: 4 });
same(each((i) => { const o = lit(i); return Object.keys(o).join("") + o.a + o.z; }), [0, 1, 2, 3, 4, 5].map((i) => "3abc" + (i + 2) + "other").join(" "), "literal");
Object.defineProperty(Object.prototype, "b", { set() { throw 1; }, configurable: true });
same(lit(1).b, 2, "literals define, setters do not run"); delete Object.prototype.b;

class Q { constructor() { this.n = new.target.name; } } class R extends Q {}
same(each((i) => new (i & 1 ? Q : R)().n), "R Q R Q R Q", "new.target");
const saved = P.prototype; P.prototype = { late: "swapped" }; same(make(1).late, "swapped", "prototype replaced");
P.prototype = 5; same(Object.getPrototypeOf(make(1)), Object.prototype, "prototype not an object"); P.prototype = saved;
function Ret(o) { this.x = 1; return o; } const ret = {};
same(new Ret(ret), ret, "constructor returns an object"); same(new Ret(5).x, 1, "constructor returns a number");
same(thrown(() => new (() => 1)()), "TypeError", "arrow"); same(thrown(() => new thrown.x()), "TypeError", "not a function");
const order = []; thrown(() => new (order.push("f"), 5)(order.push("a"))); same(order.join(""), "fa", "arguments before the check");
same(new Proxy(P, {}).prototype, P.prototype, "proxy"); same(new (new Proxy(P, {}))(8).v, 8, "new proxy");
same(new (P.bind(null, 9))().v, 9, "bound"); same(new Array(1, 2, 3, 4, 5).length, 5, "five arguments");
Object.freeze(ret); same(thrown(() => { ret.q = 1; }), "TypeError", "frozen");
(typeof print === "function" ? print : console.log)("js prototypes ok");
