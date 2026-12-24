// A function kept on the object it is called through: the compiled caller holds its body, and every change must still be seen.
const out = [];
const Vec = { dot(a, b) { return a.x * b.x + a.y * b.y; }, half: v => v / 2, n: 3 };
class Geo { static area(w, h) { return w * h; } static twice(v) { return this.area(v, 2); } }
function run(ns, geo, m) { let s = 0; const a = { x: 1, y: 2 }, b = { x: 3, y: 4 }; for (let i = 0; i < m; i++) s = (s + ns.dot(a, b) + ns.half(i) + geo.area(i, 2) + geo.twice(1)) % 1000003; return s; }
for (let r = 0; r < 40; r++) out.push(run(Vec, Geo, 3000));
Vec.dot = (a, b) => 1; out.push(run(Vec, Geo, 10));
Geo.area = function () { return this === Geo ? 5 : 6; }; out.push(run(Vec, Geo, 10));
out.push(run({ dot: () => 2, half: () => 3, n: 1 }, { area: () => 1, twice: () => 1 }, 10));
const holder = f => ({ call: f }); let t = 0;
for (let i = 0; i < 40000; i++) t += holder(i % 3 ? x => x + 1 : x => x * i).call(2); out.push(t);
const box = { f: null }; for (let i = 0; i < 20000; i++) { box.f = i % 2 ? Math.abs : Math.floor; t += box.f(-1.5); } out.push(t);
box.f = 5; try { run(box, Geo, 1); } catch (e) { out.push(e.constructor.name); }
for (let i = 0; i < 3; i++) { const o = { g: i ? 7 : () => 1 }; try { out.push(o.g()); } catch (e) { out.push(e.constructor.name); } }
console.log(out.join(' '));
