// One private place in the source can meet several keys (a class made twice), several shapes, methods, getters and objects that lack it.
const same = (got, want) => { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); };
const kind = (f) => { try { return f(); } catch (e) { return e.constructor.name; } };
const make = (Base) => class extends Base {
  #a = 1; #b = "b"; static #made = 0;
  #twice(x) { return x * 2 + this.#a; }
  get #both() { return this.#a + 10; } set #both(v) { this.#a = v; }
  constructor(a) { super(); this.#a = a; this.extra = a; }
  add(n) { this.#a += n; return this.#a; }
  up() { return this.#a++; }
  read(o) { return o.#a; }
  write(o, v) { return o.#a = v; }
  has(o) { return #a in o; }
  call(o, x) { return o.#twice(x); }
  acc(v) { this.#both = v; return this.#both; }
  or(v) { return this.#b &&= v; }
  bad() { this.#twice = 1; }
  take(xs) { [this.#a, this.#b] = xs; return this.#a + this.#b; }
  opt(o) { return o?.#a; }
};
const A = make(Object), B = make(Object), C = make(A);
const run = (T, i) => {
  const o = new T(i), p = new T(i + 1);
  same([o.add(2), o.up(), o.read(p), o.write(p, 7), p.read(p), o.has(p), o.has({}), o.call(p, i)], [i + 2, i + 2, i + 1, 7, 7, true, false, 2 * i + 7]);
  same([o.acc(5), o.or("c"), o.take([1, "z"]), o.opt(null), o.opt(p)], [15, "c", "1z", undefined, 7]);
  same(kind(() => o.bad()), "TypeError"); same(kind(() => o.read({ extra: 1 })), "TypeError"); same(kind(() => o.write({}, 1)), "TypeError"); same(kind(() => o.call({}, 1)), "TypeError");
};
for (let i = 0; i < 6000; i++) { run(A, i); if (i % 3 === 0) run(B, i); if (i % 7 === 0) run(C, i); }
const a = new A(1), b = new B(2);
for (let i = 0; i < 300; i++) { same(kind(() => a.read(b)), "TypeError"); same(kind(() => b.write(a, 1)), "TypeError"); same([a.has(b), b.has(a), a.has(a), b.has(b)], "false,false,true,true"); }
const c = new C(3); same(A.prototype.read.call(c, c), undefined); same(c.read(c), 3);
class Many { #x = 0; constructor(n) { if (n & 1) this.p = 1; if (n & 2) this.q = 1; if (n & 4) this.r = 1; } hit() { return ++this.#x; } }
const many = []; for (let i = 0; i < 8; i++) many.push(new Many(i));
let sum = 0; for (let i = 0; i < 40000; i++) sum += many[i & 7].hit();
same(sum, 8 * 5000 * 5001 / 2);
console.log("js private sites ok");
