// An empty array takes its first element like every later one, also with an unusual chain.
const out = []; const say = (...a) => out.push(a.join());
const P = Array.prototype;
for (let i = 0; i < 3; i++) { const a = []; say(a.push(i), a.length, 0 in a, 1 in a, a[1]); a.push(1, 2, 3, 4, 5); say(a, a.length); const b = []; b[0] = i; b[2] = i; say(b, 1 in b, Object.keys(b)); say([].concat([], [1]), [].length, JSON.stringify([]), Object.keys([])); }
const fz = Object.freeze([]); try { fz.push(1); } catch (e) { say(e.constructor.name, fz.length); }
const ne = Object.preventExtensions([]); try { ne.push(1); } catch (e) { say(e.constructor.name, ne.length); }
const ro = []; Object.defineProperty(ro, "length", { writable: false }); try { ro.push(1); } catch (e) { say(e.constructor.name, ro.length, 0 in ro); }
function Kid() {} Kid.prototype = []; const k = new Kid(); say(k.length, k.push(7), k.length, k[0], Kid.prototype.length); k[3] = 1; say(k.length, Object.keys(k));
let hit = 0; Object.defineProperty(P, 0, { set(v) { hit += v; }, get() { return "proto"; }, configurable: true });
{ const a = []; a.push(5); say(a.length, hit, Object.keys(a), a[0]); const b = []; b[0] = 6; say(b.length, hit, b[0]); const c = [9]; say(c[0], hit); }
delete P[0];
Object.prototype[1] = "obj"; { const a = []; say(a[1], 1 in a); a.push(1); say(a.length, a[1]); a.push(2); say(a, a[1]); } delete Object.prototype[1];
class Sub extends Array {} const s = new Sub(); s.push(1); s.push(2); say(s, s.length, s instanceof Sub);
function f(n) { const r = []; if (n & 1) r.push(n); if (n & 2) r.push(n); if (n & 4) r.push(n); return r; }
let t = 0; for (let i = 0; i < 60000; i++) { const r = f(i); t += r.length + (r[0] | 0); } say(t);
console.log(out.join("\n"));
