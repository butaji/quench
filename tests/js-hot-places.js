// A function is compiled wherever it stands: what its text alone cannot say (super, private names, new.target) comes from its place.
class Base { start(n) { return 0; } }
class Places extends Base {
  #none = 0;
  method(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; }
  hidden(n) { let s = this.#none; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; }
  above(n) { let s = super.start(n); for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; }
  get got() { let s = 0; for (let i = 0; i < 4000; i++) s = (s + i * 3) % 1000003; return s; }
  field = (n) => { let s = this.#none; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; };
  inner() { return (n) => { let s = super.start(n); for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; }; }
  static still(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; }
}
function target() { return (n) => { let s = new.target ? 1 : 0; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; }; }
const p = new Places(), o = { method(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; } }, inner = p.inner(), aimed = target();
const places = {
  expression: function (n) { let s = 0; for (let i = 0; i < n; i++) s = (s + i * 3) % 1000003; return s; },
  method: (n) => p.method(n), hidden: (n) => p.hidden(n), above: (n) => p.above(n), got: (n) => p.got, field: p.field,
  inner, still: (n) => Places.still(n), object: (n) => o.method(n), aimed,
};
const want = Array.from({ length: 4000 }, (_, i) => i * 3).reduce((a, b) => (a + b) % 1000003);
function round(run) {
  const start = Date.now();
  for (let i = 0; i < 5; i++) if (run(4000) !== want) throw new Error("wrong answer");
  return Date.now() - start;
}
for (const [name, run] of Object.entries(places)) {
  const first = Math.max(round(run), round(run));
  let rounds = 0;
  while (round(run) * 3 > first) if (++rounds === 400) throw new Error(name + " was not compiled");
}
print("js hot places ok");
