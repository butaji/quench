// A place that writes through a setter remembers where it was found: every way that can stop being true is seen.
const log = []; class A { constructor(v) { this.v = v; } get g() { return this.v; } set g(x) { log.push(['A', x]); this.v = x; } get r() { return 1; } }
class B extends A {} class C extends B {}
const put = (o, x) => { 'use strict'; o.g = x; return o.v; }, ro = (o) => { 'use strict'; try { o.r = 2; return 'set'; } catch (e) { return e.constructor.name; } };
const loose = Function('o', 'o.r = 2; return o.r'), both = (o) => { o.g += 1; o.g |= 8; return o.g; }, add = (o, x) => { o.n = x; return Object.keys(o).join(); };
for (let i = 0; i < 300; i++) { put(new A(0), i); put(new C(0), i); }
console.log(log.length, put(new C(1), 5), ro(new C(1)), ro(new C(1)), loose(new A(1)), both(new B(2)), both(new B(3)));
Object.defineProperty(B.prototype, 'g', { configurable: true, set(x) { this.v = x * 2; } }); console.log(put(new C(1), 5), put(new B(1), 5), put(new A(1), 5));
Object.defineProperty(B.prototype, 'g', { value: 7, writable: true, configurable: true }); const c = new C(1); console.log(put(c, 5), Object.keys(c).join());
Object.defineProperty(B.prototype, 'g', { value: 7, writable: false, configurable: true }); try { put(new C(1), 5); } catch (e) { console.log(e.constructor.name); }
delete B.prototype.g; console.log(put(new C(1), 6)); delete A.prototype.g; const d = new C(1); console.log(put(d, 6), Object.keys(d).join());
const own = new A(1); Object.defineProperty(own, 'g', { set(x) { this.v = -x; } }); console.log(put(own, 4), put(new A(1), 4));
const plain = {}; console.log(add({}, 1), add({}, 2)); Object.defineProperty(Object.prototype, 'n', { configurable: true, set(x) { log.push(x); } }); log.length = 0; console.log(add({}, 1) === '', log.length); delete Object.prototype.n; console.log(add({}, 1));
const p1 = { set g(x) { this.v = 'p1'; } }, p2 = { set g(x) { this.v = 'p2'; } }, m = Object.create(p1); console.log(put(m, 1), put(m, 1)); Object.setPrototypeOf(m, p2); console.log(put(m, 1));
const get = (o) => o.k, P = {}, q = Object.create(Object.create(P)); let hits = 0;
Object.defineProperty(P, 'k', { configurable: true, get() { hits++; return 'one'; } }); console.log(get(q), get(q), get(P), get(q));
Object.defineProperty(P, 'k', { get() { return 'two'; } }); console.log(get(q), get(P), get(q), hits);
Object.defineProperty(P, 'k', { get: undefined }); console.log(get(q), get(P)); Object.defineProperty(P, 'k', { value: 3, writable: true }); console.log(get(q), get(P)); P.k = 4; console.log(get(q), get(P));
P.__defineGetter__('k', function() { return this === q; }); console.log(get(q), get(P), get(Object.create(P)));
Object.defineProperty(Object.getPrototypeOf(q), 'k', { configurable: true, get() { return 'near'; } }); console.log(get(q), get(P)); delete Object.getPrototypeOf(q).k; console.log(get(q));
Object.defineProperty(String.prototype, 'kk', { configurable: true, get() { 'use strict'; return typeof this; } }); const kk = (s) => s.kk; console.log(kk('a'), kk('b'), kk(Object('c')));
