// A method that keeps running is compiled like a function, whatever words it may use only in its class.
function same(got, want) { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); }
class Base {
  constructor(x) { this.x = x; }
  up(n) { return n < 2 ? n : this.up(n - 1) + this.up(n - 2); }
}
class Next extends Base {
  #y = 1;
  constructor(x) { super(x); this.z = new.target === Next ? 1 : 2; }
  static twice(n) { return this === Next ? n * 2 : 0; }
  get y() { return this.#y; }
  set y(v) { this.#y = v; }
  #own(n) { return this.#y + n; }
  hidden(n) { return n === 0 ? this.#own(0) : this.hidden(n - 1); }
  up(n) { return n > 20 ? super.up(n) : super.up(0) + 1; }
  ["na" + "med"](n) { return (() => super.up(1) + n)(); }
  loose() { const f = function () { return this; }; return f() === undefined; }
}
const plain = { up(n) { return n < 2 ? n : this.up(n - 1) + this.up(n - 2); }, loose() { const f = function () { return this; }; return f() === undefined; }, get it() { return this.k; }, k: 3 };
const o = new Next(5);
let sum = 0, strict = 0, sloppy = 0;
for (let i = 0; i < 40000; i++) {
  o.y = i % 7;
  sum += new Next(i).z + Next.twice(1) + o.y + o.hidden(3) + o.up(1) + o.named(1) + plain.it;
  strict += o.loose(); sloppy += plain.loose();
}
same([sum, strict, sloppy], "599990,40000,0");
function time(f) { const t = Date.now(); f(); return Date.now() - t; }
// A class of its own: `super.up` above has made Base's method hot already.
const fresh = new (class { up(n) { return n < 2 ? n : this.up(n - 1) + this.up(n - 2); } })();
// A constructor is code like any other: its class has no other code here, and a derived one passes on what `super` made.
class Mixed { constructor(n) { let a = n & 1023; a = (a * 3 + 1) & 1023; a = (a * 5 + n) & 1023; a = (a ^ 77) & 1023; a = (a * 7 + 3) & 1023; a = (a * 9 + n) & 1023; a = (a ^ 99) & 1023; a = (a * 11 + 5) & 1023; a = (a * 13 + n) & 1023; a = (a ^ 55) & 1023; a = (a * 15 + 7) & 1023; a = (a * 17 + n) & 1023; this.a = a; } }
class Under extends Mixed { constructor(n) { super(n); let a = this.a; a = (a * 3 + 1) & 1023; a = (a * 5 + n) & 1023; a = (a ^ 77) & 1023; a = (a * 7 + 3) & 1023; a = (a * 9 + n) & 1023; a = (a ^ 99) & 1023; this.a = a; } }
const mixed = (C, n) => { let t = 0; for (let i = 0; i < n; i++) t += new C(i).a; return t; };
for (const C of [Mixed, Under]) {
  // 1500 rounds are too few to compile anything: what they cost is what the constructor costs before.
  const span = (n) => { const t = performance.now(); mixed(C, n); return performance.now() - t; };
  // The least of three, so that a slow first run doesn't pass for the cost of a cold constructor.
  const cold = Math.min(span(1500), span(1500), span(1500));
  same(mixed(C, 40000), C === Mixed ? 20460256 : 20459424);
  let rounds = 0;
  while (span(1500) * 3 > cold * 2) if (++rounds === 20000) throw new Error("a constructor was not compiled: " + C.name);
}
for (const run of [() => fresh.up(24), () => plain.up(24)]) {
  const first = Math.max(time(() => same(run(), 46368)), time(() => same(run(), 46368)));
  let rounds = 0;
  while (time(run) * 2 > first) if (++rounds === 400) throw new Error("a method was not compiled: " + run);
}
{
  // Every form of constructor answers the same before and after it is compiled.
  let made = 0;
  class Plain { constructor(a, b = a + 1, ...more) { this.sum = a + b + more.length + arguments.length; this.me = () => this; made++; } }
  class Gives { constructor(x) { this.lost = 1; if (x % 2) return { x }; return 7; } }
  class Hidden { #p = 4; at = this.#p + 1; static #n = 0; constructor() { this.#p += this.at; Hidden.#n++; } get p() { return this.#p; } static get n() { return Hidden.#n; } }
  class Under extends Hidden { constructor(late) { if (late) (() => super())(); else super(); this.t = new.target.name; } }
  class Twice extends Plain { constructor() { super(1); super(2); } }
  class Never extends Plain { constructor(x) { if (x) super(x); } }
  class Odd extends Plain { constructor(x) { super(x); return x; } }
  const why = (f) => { try { f(); return "none"; } catch (e) { return e.name; } };
  const line = (i) => {
    const p = new Plain(i % 5, undefined, 1, 2), u = new Under(i & 1);
    return [p.sum, p.me() === p, new Gives(1).x, new Gives(2).lost, u.p, u.at, u.t, why(() => new Twice()), why(() => new Never(0)), why(() => new Odd(3)), why(() => Plain(1)), Reflect.construct(Under, [0], Plain) instanceof Plain].join();
  };
  const want = [0, 1, 2, 3, 4].map((k) => [k * 2 + 7, true, 1, 1, 9, 5, "Under", "ReferenceError", "ReferenceError", "TypeError", "TypeError", true].join());
  for (let i = 0; i < 12000; i++) same(line(i), want[i % 5]);
  same([made, Hidden.n], [48000, 24000]);
}
{
  // Compiled code holds the one null there is: a constant built around it must not hold a copy.
  function find(list, x) { for (; list !== null; list = list.next) if (list.v === x) return list; return null; }
  function none(x) { return x < 0 ? undefined : null; }
  function pick(x) { switch (x % 3) { case 0: return null; case 1: return x; } return undefined; }
  let list = null;
  for (let i = 0; i < 5; i++) list = { v: i, next: list };
  let nulls = 0, total = 0;
  for (let i = 0; i < 200000; i++) {
    if (find(list, 9) === null) nulls++;
    if (none(i) === null) nulls++;
    if (pick(i) === null) total++;
    if (find(list, 2).v !== 2) throw new Error("not found");
  }
  if (nulls !== 400000 || total !== 66667) throw new Error("another null: " + nulls + " " + total);
}
{
  // Each run of a class makes private names of its own, also when the code around it is compiled.
  function made() { return class { #x = 1; get(o) { return o.#x; } }; }
  let wrong = 0;
  for (let i = 0; i < 6000; i++) {
    const a = new (made())(), b = new (made())();
    if (a.get(a) !== 1) wrong++;
    try { a.get(b); wrong++; } catch (e) { if (!(e instanceof TypeError)) throw e; }
  }
  same(wrong, 0);
}
{
  class Spot { constructor(x, y) { this.x = x; this.y = y; } }
  class Lens { constructor(screen) { this.screen = screen; } ray(a, b) { return new Spot(this.screen.x - a * 1, this.screen.y - b * 1); } }
  class View {
    constructor(lens, w, h) { this.lens = lens; this.w = w; this.h = h; }
    at(x, y) { const a = x * 1 / this.w * 2 - 1, b = y * 1 / this.h * 2 - 1; return this.lens.ray(a, b); }
  }
  const view = new View(new Lens(new Spot(3, 4)), 40, 50);
  let sum = 0;
  for (let i = 0; i < 400; i++) for (let y = 0; y < 50; y++) for (let x = 0; x < 40; x++) { const p = view.at(x, y); sum += p.x + p.y; }
  if (Math.round(sum) !== 5636000) throw new Error('a whole product handed to a method: ' + sum);
}
console.log("js hot method ok");
