// instanceof in a compiled function decides on the learned class, and still sees every change of it.
class A { constructor(x) { this.x = x; } }
class B extends A {}
function C(x) { this.x = x; }
function D() {}
const ns = { E: class E {} };
function count(xs, K) { let n = 0; for (let i = 0; i < xs.length; i++) if (xs[i] instanceof K) n++; return n; }
function named(v) { return (v instanceof A ? 1 : 0) + (v instanceof B ? 2 : 0) + (v instanceof C ? 4 : 0) + (v instanceof ns.E ? 8 : 0); }
const xs = [new A(1), new B(2), new C(3), new D(), new ns.E(), {}, null, 5, "s", undefined, Object.create(new B(1)), new Proxy(new C(1), {})];
let t = 0;
for (let k = 0; k < 60000; k++) for (let i = 0; i < xs.length; i++) t += named(xs[i]);
console.log(t, xs.map(named).join());
for (let k = 0; k < 40000; k++) t += count(xs, A);
console.log(t, count(xs, A), count(xs, B), count(xs, C), count(xs, D), count(xs, Object));
const old = C.prototype;
C.prototype = { z: 1 };
console.log(named(xs[2]), named(new C(1)), named(Object.create(old)));
C.prototype = 5;
try { named(xs[0]); console.log("no error"); } catch (e) { console.log(e instanceof TypeError); }
C.prototype = old;
let asked = 0;
Object.defineProperty(A, Symbol.hasInstance, { value(v) { asked++; return v === 5; }, configurable: true });
console.log(named(5), named(xs[0]), named(xs[1]), asked);
delete A[Symbol.hasInstance];
Object.setPrototypeOf(xs[2], A.prototype);
console.log(xs.map(named).join(), count(xs, C.bind(null)));
try { count(xs, {}); } catch (e) { console.log(e instanceof TypeError); }
try { count(xs, () => 1); } catch (e) { console.log(e instanceof TypeError); }
Object.setPrototypeOf(B, { [Symbol.hasInstance]: () => true });
console.log(named(1), named(xs[0]));
