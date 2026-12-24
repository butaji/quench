// The arguments object is made when something looks at it as an object. Nothing may tell.
function same(got, want, what) { if (got !== want) throw new Error(what + ": got " + String(got) + ", want " + String(want)); }
const each = (f, want, what) => { for (let i = 0; i < 4; i++) same(String(f(i)), want, what); };
const str = Object.prototype.toString;
function thrown(f) { try { return f(); } catch (e) { return e.constructor.name; } }

function at(a, b) { return [arguments.length, arguments[0], arguments[1], arguments[2], arguments[9], arguments[-1], arguments["1"], arguments.zip].join(); }
each(() => at(1, 2, 3), "3,1,2,3,,,2,", "reads"); each(() => at(), "0,,,,,,,", "reads of none");
each(() => at.apply(null, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]), "10,0,1,2,9,,1,", "reads of many");
function sum() { let s = 0; for (let i = 0; i < arguments.length; i++) s += arguments[i]; return s; }
each(() => sum(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12), "78", "loop");

function Animal() { this.init.apply(this, arguments); }
Animal.prototype.init = function (n, k) { this.n = n; this.k = k; this.c = arguments.length; };
each((i) => { const a = new Animal("x", 2, 3); return a.n + a.k + a.c; }, "x23", "handed on");
function mapped(a, b) { a = "A"; return tell.apply(this, arguments); } function tell() { return [].slice.call(arguments).join("-"); }
each(() => mapped(1, 2, 3), "A-2-3", "handed on after a write"); each(() => mapped(), "", "a write maps nothing without a value");
function twice(a, a, b) { a = 9; b = 8; return tell.apply(null, arguments); } each(() => twice(1, 2, 3), "1-9-8", "one name twice");
function strict(a) { "use strict"; a = 5; return arguments[0] + tell.apply(null, arguments); } each(() => strict(1), "11", "strict");
function dflt(a, b = 4) { a = 5; return arguments[0] + ":" + arguments.length + tell.apply(null, arguments); } each(() => dflt(1), "1:11", "defaults");
function live(a) { arguments[0] = 7; const x = a; a = 8; return x + "" + arguments[0]; } each(() => live(1), "78", "both ways");
function lateIndex(a, b) { return arguments[(a = 5, 0)] + arguments[(b = 6, 1)]; } each(() => lateIndex(1, 2), "11", "index with a write");
function later(a) { const f = () => arguments; a = 3; return f; } same(later(1, 2)()[0], 3, "kept by an arrow"); { const f = later(1); same(f(), f(), "one object"); }
function whole(a) { const q = () => 1; q(); return arguments; } same(whole(5, 6)[0], 5, "handed out beside an arrow");
function inner(a) { return (() => arguments[0] + arguments.length)(); } each(() => inner(4, 5), "6", "from an arrow");
function id() { return arguments === arguments; } each(id, "true", "itself");
function shape() { const d = Object.getOwnPropertyDescriptor(arguments, "length"); return str.call(arguments) + Object.keys(arguments) + d.enumerable + d.value + Object.getOwnPropertyNames(arguments) + typeof arguments + (arguments.callee === shape) + (arguments instanceof Object) + JSON.stringify(arguments); }
each(() => shape("p", "q"), '[object Arguments]0,1false20,1,length,calleeobjecttruetrue{"0":"p","1":"q"}', "as an object");
function spreads() { return [...arguments].join() + Math.max(...arguments) + Array.from(arguments).length; } each(() => spreads(3, 1), "3,132", "spread");
function set() { arguments = 5; return arguments; } each(set, "5", "assigned"); function param(arguments) { return arguments; } each(() => param(6), "6", "a parameter");
function v() { var arguments; return arguments.length; } each(() => v(1, 2), "2", "var"); function fn2() { function arguments() {} return typeof arguments; } each(fn2, "function", "function");
function longer() { arguments.length = 1; arguments[5] = 1; return arguments.length + tell.apply(null, arguments); } each(() => longer(3, 4), "13", "length written");
function gone(a) { delete arguments[0]; a = 2; return String(arguments[0]) + arguments.length; } each(() => gone(1), "undefined1", "deleted");
Object.prototype[3] = "proto"; each(() => at3(1), "proto", "past the end"); function at3() { return arguments[3]; } delete Object.prototype[3];
function ev(a) { a = 2; return eval("arguments[0] + arguments.length"); } each(() => ev(1), "3", "eval"); function* gen(a) { yield arguments[0]; a = 4; yield arguments[0]; yield* arguments; } same([...gen(1, 2)].join(), "1,4,4,2", "generator");
class C { constructor() { this.a = arguments[1] + arguments.length; } m() { return super.toString.apply(this, arguments); } } class D extends C { constructor() { super(...arguments); this.b = arguments.length; } }
each(() => { const d = new D(1, 2); return d.a + "" + d.b + d.m(); }, "42[object Object]", "class");
const own = { apply(x, y) { return typeof x + y.length + str.call(y); } }; function custom() { return own.apply(this, arguments); } each(() => custom.call(1, 2, 3), "object2[object Arguments]", "another apply");
const save = Function.prototype.apply; function P(x) { return tell.apply(x, arguments); } P(1);
Function.prototype.apply = function (t, a) { return "mine" + a.length; }; same(P(1, 2), "mine2", "apply replaced"); Function.prototype.apply = save; same(P(1, 2), "1-2", "apply restored");
function bad() { return thrown(() => ({ apply: save }).apply(null, arguments)); } each(() => bad(1), "TypeError", "not a function"); function nul() { return ({}).x?.apply(1, arguments); } each(() => nul(1), "undefined", "optional");
function wth(o) { with (o) { return arguments.length; } } same(wth({ arguments: "four" }), 4, "with"); same(wth({}), 1, "with, own");
function call0() { return arguments[0](1); } same(call0(function (x) { return this.length + x; }), 2, "a call on an element"); function rec(n) { return n ? rec.apply(this, [n - 1, ...arguments]) : arguments.length; } same(rec(5), 6, "recursion");
// A list whose end is known while its function is compiled holds the runtime's own null, not a copy of it.
function endsNull(s) { return [s, null]; } function onlyNulls(s) { return [null, s, null, null]; }
function nullsKept(k) { return endsNull(k)[1] === null && onlyNulls(k)[0] === null && onlyNulls(k)[3] === null; }
for (let k = 0, until = Date.now() + 700; k < 30000 || Date.now() < until; k++) if (!nullsKept(k)) throw new Error("a copied null at " + k);
(typeof print === "function" ? print : console.log)("js arguments ok");
