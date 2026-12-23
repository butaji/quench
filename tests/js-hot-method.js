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
// The loop above may have compiled Base's and plain's methods already, so the timed ones are new.
class Timed { up(n) { return n < 2 ? n : this.up(n - 1) + this.up(n - 2); } }
for (const x of [new Timed(), { up(n) { return n < 2 ? n : this.up(n - 1) + this.up(n - 2); } }]) {
  const first = Math.max(time(() => same(x.up(24), 46368)), time(() => same(x.up(24), 46368)));
  let rounds = 0;
  while (time(() => x.up(24)) * 2 > first) if (++rounds === 400) throw new Error("a method was not compiled");
}
print("js hot method ok");
