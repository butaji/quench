const r = x => { calls++; return 1 }, x = {}; let calls = 0, all;
const f = () => { const y = (x.done ??= r(x)); return y }; console.log(f(), f(), calls);
const v = p => { let m = (all ??= new Map).get(p); return m }; console.log(v(1), all.size);
const g = o => { if (o.a &&= o.b > 1) return o.a; return 'no' }; console.log(g({ a: 1, b: 2 }), g({ a: 1, b: 0 }), g({ a: 0 }));
(async () => { const x = {}; await (x.done ??= r(x)); console.log(x.done, calls) })();
