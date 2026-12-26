// script
// splice and unshift move whole runs of an array. Holes, setters on the prototype, frozen parts and array-likes keep their own rules.
const show = a => { let s = a.length + ":"; for (let i = 0; i < a.length; i++) s += (i in a ? String(a[i]) : "_") + ","; return s; };
for (const n of [0, 1, 5, 40]) for (const st of [0, 1, 3, 39, -2]) for (const dc of [0, 1, 4]) for (const ins of [0, 1, 3, 9]) {
  const a = Array.from({ length: n }, (_, i) => i), r = a.splice(st, dc, ...Array(ins).fill("x")); if ((n + ins) % 3 === 0 || n < 5) print(show(a), show(r));
}
const q = []; for (let i = 0; i < 300; i++) { q.unshift(i, -i); if (i % 3 === 0) q.splice(i, 2); if (i % 7 === 0) q.splice(2, 1, "a", "b"); } print(q.length, q.slice(0, 12).join(), q.slice(-9).join());
const h = [1, , 3, , 5, 6]; h.unshift("u"); print(show(h)); h.splice(1, 1); print(show(h)); h.splice(1, 0, 7, 8, 9); print(show(h)); h.splice(0, 6); print(show(h));
const big = [1, 2, 3]; big.length = 10; big.unshift(0, 0); print(show(big)); big.splice(1, 3); print(show(big));
let log = []; Object.defineProperty(Array.prototype, 4, { configurable: true, set(v) { log.push(v); }, get() { return "proto"; } });
const p = [1, 2, 3]; p.unshift(8, 9); print(p.length, Object.keys(p).join(), log.join()); const w = [1, 2, 3, , 5]; w.splice(1, 1); print(Object.keys(w).join(), w[3], w[4]); delete Array.prototype[4];
const tryIt = f => { try { return f(); } catch (e) { return e.name; } };
const fz = Object.freeze([1, 2, 3]); print(tryIt(() => fz.unshift(0)), tryIt(() => fz.splice(0, 1)), fz.join());
const sl = Object.seal([1, 2, 3]); print(tryIt(() => sl.splice(0, 1)), show(sl)); const ne = Object.preventExtensions([1, 2, 3]); print(tryIt(() => ne.unshift(0)), show(ne));
const lk = [1, 2, 3]; Object.defineProperty(lk, "length", { writable: false }); print(tryIt(() => lk.unshift(0)), tryIt(() => lk.splice(0, 1)), show(lk));
const nc = [1, 2, 3, 4]; Object.defineProperty(nc, 3, { value: 4, configurable: false }); print(tryIt(() => nc.splice(0, 2)), show(nc));
const like = { length: 3, 0: "a", 1: "b", 2: "c" }; print(Array.prototype.unshift.call(like, "z"), JSON.stringify(like)); Array.prototype.splice.call(like, 1, 2, "n"); print(JSON.stringify(like));
const objs = Array.from({ length: 50 }, (_, i) => ({ i })); for (let r = 0; r < 200; r++) { objs.unshift(objs.pop()); objs.splice(10, 0, ...objs.splice(20, 5)); } print(objs.map(o => o.i).join());
