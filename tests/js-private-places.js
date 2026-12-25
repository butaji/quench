// A private field remembers its place: classes run twice, missing fields, read-only methods, frozen and odd receivers stay right.
const out = [];
const tried = f => { try { return String(f()); } catch (e) { return e.constructor.name; } };
function make(tag) {
  return class {
    #x = tag; y = 1; #n = 0; #late;
    get #acc() { return this.#n * 2; } set #acc(v) { this.#n = v; }
    #twice(k) { return k * 2 + this.#n; }
    get x() { return this.#x; } set x(v) { this.#x = v; }
    static read(o) { return o.#x; } static write(o, v) { o.#x = v; return o.#x; }
    static has(o) { return #x in o; }
    bump() { this.#n++; this.#n += 2; return this.#n; }
    acc(v) { this.#acc = v; return this.#acc; }
    twice(k) { return this.#twice(k); }
    spoil() { this.#twice = 1; }
    late(v) { this.#late = v; return this.#late; }
  };
}
const A = make('a'), B = make('b');
for (let i = 0; i < 50; i++) {
  const a = new A(), b = new B(), odd = i % 2 ? a : b;
  out.push(a.x, b.x, tried(() => A.read(odd)), tried(() => B.read(odd)), A.has(odd), B.has(odd), tried(() => A.write(odd, i)));
  if (i % 3 == 0) Object.freeze(a);
  if (i % 5 == 0) for (let k = 0; k < 40; k++) b['k' + k + '_' + i] = k;
  a.x = i; b.x = -i;
  out.push(a.x, b.x, a.bump(), b.bump(), a.acc(i), b.twice(i), tried(() => a.spoil()), a.late(i), b.late('z'), Object.keys(a).join());
}
// Fields added to objects a constructor hands back: plain, array, proxy, frozen, and the same one twice.
class Give { constructor(o) { return o; } }
class Stamp extends Give { #mark = 7; #m() { return this.#mark; } static of(o) { return o.#m(); } static in(o) { return #mark in o; } }
let traps = 0;
for (let i = 0; i < 8; i++) {
  const plain = {}, arr = [i], px = new Proxy({}, { has() { traps++; return true; }, defineProperty() { traps++; return true; } }), dead = Object.freeze({});
  for (const o of [plain, arr, px]) { new Stamp(o); out.push(Stamp.of(o), Stamp.in(o)); }
  out.push(tried(() => new Stamp(plain)), Stamp.in({}), tried(() => Stamp.of({})), tried(() => Stamp.in(1)), tried(() => Stamp.of(null)), arr.length);
  out.push(tried(() => Object.isFrozen(dead)));
}
// Public fields: a prototype setter is not called, computed and numeric keys, a dictionary receiver, a subclass of Array.
let sets = 0;
class P { set v(x) { sets++; } }
const key = 'c' + 1;
class Q extends P { v = 3; [key] = 4; 5 = 6; w = this.v + 1; }
class R extends Array { t = 9; #u = 8; u() { return this.#u; } }
for (let i = 0; i < 5; i++) { const q = new Q(), r = new R(); r.push(i); out.push(JSON.stringify(q), JSON.stringify(Object.getOwnPropertyDescriptor(q, 'v')), r.t, r.u(), r.length); }
class S { static #count = 0; static next() { return ++S.#count; } static peek(o) { return o.#count; } }
for (let i = 0; i < 5; i++) out.push(S.next()); out.push(S.peek(S), tried(() => S.peek(class extends S {})));
let h = 0; const text = out.map(String).join('|'); for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) | 0;
console.log(out.length, sets, traps, h);
console.log(out.slice(0, 34).map(String).join(' ')); console.log(out.slice(-40).map(String).join(' '));
