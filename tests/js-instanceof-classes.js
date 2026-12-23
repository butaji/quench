let out = [];
function is(v, f) { return v instanceof f; }
function tryIs(v, f) { try { return is(v, f); } catch (e) { return e.constructor.name; } }
function A() {} function B() {}
B.prototype = Object.create(A.prototype);
class C extends A {} class D extends C {}
const a = new A(), b = new B(), d = new D();
for (let i = 0; i < 300; i++) if (!(is(a, A) && !is(a, B) && is(b, A) && is(b, B) && is(d, C) && is(d, A) && !is(1, A) && !is(null, A))) throw new Error("wrong at " + i);
const oldB = b; B.prototype = {}; out.push(is(oldB, B), is(new B(), B));
Object.setPrototypeOf(b, null); out.push(is(b, A));
Object.setPrototypeOf(C.prototype, null); out.push(is(d, A), is(d, C));
function own(v, f) { return v instanceof f; }
function E() {} const e = new E(); for (let i = 0; i < 50; i++) own(e, E);
Object.defineProperty(E, Symbol.hasInstance, { value: () => false, configurable: true }); out.push(own(e, E));
delete E[Symbol.hasInstance]; out.push(own(e, E));
function up(v, f) { return v instanceof f; }
class P { static [Symbol.hasInstance](v) { return v === 7; } } class Q extends P {}
class R {} for (let i = 0; i < 50; i++) up(new R(), R);
out.push(up(7, Q), up(new Q(), Q), up(new R(), R)); Object.setPrototypeOf(R, P); out.push(up(new R(), R), up(7, R));
const bound = A.bind(null), twice = bound.bind(1); out.push(is(a, bound), is(a, twice), is({}, bound));
function N() {} const n = new N(); is(n, N); N.prototype = 5; out.push(tryIs(n, N), tryIs(5, N));
out.push(tryIs(a, {}), tryIs(a, 5), tryIs(a, () => 1), tryIs(1, () => 1), tryIs(a, new Proxy(A, {})), tryIs(new Proxy(a, {}), A));
let gets = 0; const G = Object.defineProperty(function () {}.bind(), "prototype", { get() { gets++; return A.prototype; } });
out.push(tryIs(a, G), gets);
const saved = Object.getOwnPropertyDescriptor(Function.prototype, Symbol.hasInstance); out.push(saved.writable, saved.value.name, saved.value.call(A, a), saved.value.call({}, a));
const got = out.join(), want = "false,true,false,false,true,false,true,true,false,true,false,true,true,true,false,TypeError,false,TypeError,TypeError,TypeError,false,true,true,false,0,false,[Symbol.hasInstance],true,false";
if (got !== want) throw new Error(got);
console.log("js instanceof classes ok");
