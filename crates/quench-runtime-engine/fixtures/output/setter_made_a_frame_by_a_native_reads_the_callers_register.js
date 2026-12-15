// forms: Specialized
 let cnt = 0; class OV { constructor() { this.obs = new Set(); } get() { if (++cnt > 10000) throw new Error("spin"); this.obs.add(1); return 1; } set(v) { this.obs.forEach(x => {}); } } const A = new OV(), C = new OV(); const o = { get a() { return A.get(); }, set c(v) { C.set(v); } }; function run(n) { let s = 0; for (let i = 0; i < n; i++) { s += o.a; o.c = i; } return s; } print(run(8) + ":" + cnt); 
// expect: 8:8
