// A member read, called or written by a symbol: what the place remembers never outlives what it was true for.
const a = Symbol("a"), b = Symbol("b"), log = [];
const tried = (f) => { try { return String(f()); } catch (e) { return e.name; } };
const get = (o, k) => o[k], put = (o, k, v) => { "use strict"; return (o[k] = v); }, call = (o, k, v) => o[k](v);
class Up { [a]() { return "up a"; } get [b]() { return "get " + this.n; } set [b](v) { log.push("set " + v); } }
class Down extends Up { constructor(n) { super(); this.n = n; } }
const make = [() => new Down(1), () => new Up(), () => ({ [a]: () => "own a", [b]: 2 }), () => [1, 2], () => new Uint8Array(2), () => function f() {}, () => Object.create(null)];
for (let turn = 0; turn < 3; turn++) for (const m of make) {
  const o = m();
  console.log(tried(() => typeof get(o, a)), tried(() => get(o, b)), tried(() => call(o, a)), tried(() => put(o, b, turn)), tried(() => get(o, b)));
}
for (const v of [undefined, null, 5, "text", true]) console.log(tried(() => get(v, a)), tried(() => put(v, a, 1)), tried(() => call(v, a)));
const d = new Down(3), read = () => d[a]();
console.log(read(), read()); Up.prototype[a] = () => "changed"; console.log(read()); d[a] = () => "own"; console.log(read()); delete d[a]; console.log(read()); delete Up.prototype[a]; console.log(tried(read));
Object.setPrototypeOf(d, { [a]: () => "other" }); console.log(read());
const f = Object.freeze({ [a]: 1 }); console.log(tried(() => put(f, a, 2)), f[a]);
const p = new Proxy({}, { get: (t, k) => "trap " + String(k.description), set: (t, k, v) => (log.push("trap set"), true) });
for (let i = 0; i < 3; i++) { get(p, a); put(p, a, i); }
console.log(get(p, a), log.join());
const keys = [a, "x", b, 0, "0", 1.5, a, Symbol.iterator, "length"], many = { [a]: "A", [b]: "B", x: "X", 0: "zero", 1.5: "half" };
console.log(keys.map((k) => String(many[k])).join()); for (const k of keys) many[k] = k === "x" ? 1 : 2; console.log(keys.map((k) => String(many[k])).join());
let big = {}; for (let i = 0; i < 300; i++) big["p" + i] = i; big[a] = "dictionary"; for (let i = 0; i < 3; i++) console.log(get(big, a)); delete big[a]; console.log(get(big, a));
const c = { [a]: 1 }; for (let i = 0; i < 5; i++) c[a] += 1, c[a]++; console.log(c[a], c?.[a], (c[b] ??= 7), c[b]);
