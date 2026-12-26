// a write at a place known only at run time may hit an item or a field that was read before
function items(t, i, v) { const a = t[0]; if (a === 1) t[i] = v; const b = t[0]; t[i] = v; return [a, b, t[0]]; }
function kinds(t, i, v) { let x = 0; if (typeof t[0] === "number") { x = t[0] + 1; t[i] = v; x = x + t[0]; } return x; }
function field(o, k, v) { const a = o.p; o[k] = v; const b = o.p; o.p = a; o[k] = v; return [a, b, o.p]; }
function swap(o, i, j) { const x = o.v[i]; o.v[i] = o.v[j]; o.v[j] = x; return [o.v[0], o.v.length]; }
class P { constructor() { this.p = 1; this.q = 2; } }
const out = [];
for (let n = 0; n < 3000000; n++) {
  const k = n % 2 ? "p" : "q";
  out[n % 30] = [items([1, 2, 3], n % 3, "s"), items([1, 2, 3], n % 3, 7.5), kinds([1, 2, 3], n % 3, "0.5"), field({ p: 1, q: 2 }, k, n % 5), field(new P(), k, n % 7), swap({ v: [1, 2, 3] }, 0, n % 3)].join(" ");
}
console.log(out.join("\n"));
