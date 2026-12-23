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
for (const x of [fresh, plain]) {
  const first = Math.max(time(() => same(x.up(24), 46368)), time(() => same(x.up(24), 46368)));
  let rounds = 0;
  while (time(() => x.up(24)) * 2 > first) if (++rounds === 400) throw new Error("a method was not compiled");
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
print("js hot method ok");
