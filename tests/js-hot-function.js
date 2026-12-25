// A function that keeps running is compiled while it runs: it gets much faster and the answers stay the same.
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
const table = [1, {
  add(a, b) { return a + b + this.base; },
  base: 10,
}];
const twice = (f) => (x) => f(f(x));
function same(got, want) { if (got !== want) throw new Error("got " + got + ", want " + want); }
function round() {
  const start = Date.now();
  same(fib(26), 121393);
  return Date.now() - start;
}
const first = Math.max(round(), round());
let rounds = 0;
while (round() * 3 > first) if (++rounds === 400) throw new Error("nothing was compiled");
for (let r = 0; r < 20; r++) {
  let sum = 0;
  for (let i = 0; i < 20000; i++) sum = table[1].add(sum, twice((x) => x + 1)(i)) % 1000003;
  same(sum, 229400);
}
function literal(i) { return [i, null, , 3]; }
for (let i = 0; i < 300000; i++) { const a = literal(i); if (a[1] !== null || 2 in a) throw new Error("null or a hole in a hot literal was copied at " + i); }
// typeof against a word, ++ on what is not a number yet, and reads up a prototype chain answer the same when compiled.
const kindNames = ["number", "string", "boolean", "undefined", "symbol", "bigint", "function", "object", "no such kind"];
const kindsOf = (v) => [typeof v === "number", typeof v === "string", typeof v == "boolean", typeof v === "undefined", typeof v === "symbol", typeof v === "bigint", typeof v === "function", typeof v === "object", typeof v === "no such kind"];
const kindsNot = (v) => [typeof v !== "number", typeof v !== "string", typeof v != "boolean", typeof v !== "undefined", typeof v !== "symbol", typeof v !== "bigint", typeof v !== "function", typeof v !== "object", typeof v !== "no such kind"];
const things = [1, 1.5, NaN, "a", "a" + twice, true, null, undefined, twice, class {}, {}, [], Symbol(), 10n, new Proxy(twice, {}), new Proxy({}, {})];
function counted(v) { let a = v; const old = a++; return [old, a, ++a].join(); }
class Base { constructor() { this.a = 1; } m() { return this.a; } get g() { return this.a + 1; } }
class Deep extends (class extends Base {}) {}
const holders = [new Base(), new Deep(), Object.create(new Deep()), { a: 5, m() { return 9; }, g: 3 }];
const read = (o) => o.m() + o.g + (o.missing === undefined ? 1 : 0);
for (let r = 0; r < 20000; r++) {
  const v = things[r % things.length], word = typeof v, yes = kindsOf(v), no = kindsNot(v);
  for (let i = 0; i < kindNames.length; i++) if (yes[i] !== (word === kindNames[i]) || no[i] === yes[i]) throw new Error("typeof " + word);
  same(counted({ valueOf() { return 41; } }), "41,42,43");
  same(counted("5"), "5,6,7");
  same(counted(7n), "7,8,9");
  same(read(holders[r % 4]), [4, 4, 4, 13][r % 4]);
}
// The rest of a division goes to a function of the runtime, which takes its numbers like any other caller's.
const rest = (x, y) => x % y;
const rests = [[1.5, 4294967296, 1.5], [1, 0.75, 0.25], [5e9, 3, 2], [-1.5, 1, -0.5], [1.5, Infinity, 1.5], [7, 0, NaN], [Infinity, 2, NaN], [-4, 2, -0], [1, 9007199254740991, 1]];
for (let r = 0; r < 20000; r++) { const [x, y, want] = rests[r % rests.length]; if (!Object.is(rest(x, y), want)) throw new Error(x + " % " + y + " gave " + rest(x, y)); }
try { for (const u of [null]) u.name; throw new Error("null was read"); } catch (e) { same(e.message, "Cannot read properties of null (reading 'name')"); }
console.log("js hot function ok");
