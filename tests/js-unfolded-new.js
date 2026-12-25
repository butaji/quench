// A constructor unfolded where it is called with new: functions and classes, fields, a changed prototype, returned objects, new.target and plain calls stay right.
let out = [];
class V { constructor(x, y) { this.x = x; this.y = y; } len() { return this.x + this.y; } }
class W { #n = 1; k = 2; constructor(v) { this.v = v; if (v === 7) this.odd = true; } n() { return this.#n + this.k + this.v; } }
class D extends V { constructor(x) { super(x, 1); this.z = x; } }
class E2 { } class G { a = 1; }
function P(x) { this.x = x; } P.prototype.twice = function () { return this.x * 2; };
function Q(x) { if (x % 100 === 3) return { q: x }; this.q = x + 1; }
function T(x) { this.t = new.target === T; this.x = x; }
const Arrow = () => 1, obj = { m() {} };
function run(n, F) {
  let s = 0;
  for (let i = 0; i < n; i++) {
    const v = new V(i, 1), w = new W(i & 7), d = new D(i), p = new P(new V(i, 2)), q = new Q(i), t = new T(i), f = new F(i, 5, 6, 7), e = new E2, g = new G();
    s += v.len() + w.n() + (w.odd ? 1 : 0) + d.len() + d.z + p.x.len() + q.q + (t.t ? 1 : 0) + (f.x | 0) + g.a + (e instanceof E2);
  }
  return s;
}
for (let k = 0; k < 40; k++) run(500, k % 3 ? V : P);
out.push(run(500, V), run(500, P), run(500, function (x) { this.x = -x; }));
const old = new P(4); P.prototype = { twice() { return this.x * 3; } };
function late(n) { let s = 0; for (let i = 0; i < n; i++) s += new P(i).twice(); return s; }
for (let k = 0; k < 40; k++) late(300); out.push(old.twice(), late(300));
P.prototype = null; out.push(Object.getPrototypeOf(new P(1)) === Object.prototype, run(300, P)); try { late(3); } catch (e) { out.push(e.constructor.name); }
function bad(F) { try { return typeof new F(1); } catch (e) { return e.constructor.name; } }
function call(o) { try { return typeof o.f(1); } catch (e) { return e.constructor.name; } }
for (let k = 0; k < 3000; k++) { bad(V); call({ f: V }); } out.push(bad(V), bad(Arrow), bad(obj.m), bad(3), call({ f: V }), call({ f: P }));
const objs = []; for (let i = 0; i < 3; i++) objs.push(Object.keys(new W(7)).join(), new V(1, 2).constructor.name); out.push(objs.join(" "));
const text = out.join(" ");
console.log(text === "755799 755799 506299 8 134550 true 273476 TypeError object TypeError TypeError TypeError TypeError undefined k,v,odd V k,v,odd V k,v,odd V" ? "js unfolded new ok" : text);
