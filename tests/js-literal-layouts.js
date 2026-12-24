// A literal with fixed names gets its layout in one step: order, flags, repeats and odd names stay as written.
const out = []; const say = (x) => out.push(typeof x === "string" ? x : JSON.stringify(x));
const keys = (o) => Reflect.ownKeys(o).map(String).join();
function make(i) { return { a: i, b: i + 1, c: { d: i, e: [i] } }; }
for (let i = 0; i < 5; i++) { const o = make(i); say(o); o.z = i; delete o.a; say(keys(o)); say(make(i)); }
say(Object.getOwnPropertyDescriptor(make(1), "b"));
for (let i = 0; i < 3; i++) {
  say({ a: 1, b: 2, a: 3 }); say(keys({ b: 1, 1: 2, a: 3, 0: 4 })); say(keys({ "x y": 1, "10": 2, "-1": 3, "01": 4, 1.5: 5 }));
  const p = { __proto__: { up: 7 }, own: 1 }; say(p.up + keys(p)); const q = { "__proto__": null, own: 1 }; say(String(Object.getPrototypeOf(q)));
  const __proto__ = 5; const s = { __proto__ }; say(keys(s) + s.__proto__);
  const f = { fn: function () {}, ar: () => 0, cl: class {}, m() {}, get g() { return 9; }, ["co" + i]: 1, ...{ sp: 2, fn: 3 } };
  say(keys(f)); const g = { fn: function () {}, ar: () => 0, cl: class {}, named: function own() {} }; say([g.fn.name, g.ar.name, g.cl.name, g.named.name].join());
}
const log = []; const t = (x) => (log.push(x), x);
say({ a: t(1), b: t(2), c: t(3) }); say(log);
let n = 0; const boom = () => { if (n++ === 1) throw new Error("mid"); return n; };
for (let i = 0; i < 3; i++) try { say({ a: 1, b: boom(), c: 3 }); } catch (e) { say(e.message); }
function* g() { const o = { a: yield 1, b: yield 2, c: yield 3 }; return o; }
const it = g(); it.next(); it.next("x"); it.next("y"); say(it.next("z"));
const rec = (d) => ({ d, next: d ? rec(d - 1) : null, tail: d }); say(rec(4));
const wide = new Function("i", "return {" + Array.from({ length: 31 }, (_, k) => "k" + k + ":i+" + k).join() + "}");
const wider = new Function("i", "return {" + Array.from({ length: 80 }, (_, k) => "k" + k + ":i+" + k).join() + "}");
for (let i = 0; i < 3; i++) { say(wide(i)); say(wider(i)); const w = wide(i); w.more = 1; w.again = 2; say(w.k30 + w.more + w.again + keys(w)); }
const many = []; for (let i = 0; i < 3000; i++) many.push(new Function("return {a" + i + ":1,b" + i + ":2,c:3}")()); say(many.reduce((s, o, i) => s + o["a" + i] + o["b" + i] + o.c, 0));
const fr = Object.freeze({ a: 1, b: 2 }); try { "use strict"; fr.a = 5; } catch {} say(fr); say({ a: 1, b: 2 });
let garbage = 0; for (let i = 0; i < 30000; i++) { const o = { a: [i], b: "s" + i, c: { x: [i, i] } }; garbage += o.a[0] + o.b.length + o.c.x[1]; } say(garbage);
for (let i = 0; i < 40000; i++) { const o = { p: i, q: i * 0.5, r: null }; if (o.p !== i || o.q !== i / 2 || o.r !== null) throw 1; }
console.log(out.join("\n"));
