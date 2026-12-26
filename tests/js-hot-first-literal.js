// An object literal as the first statement of a hot function, alone and inside other literals.
function lone(n) { var o = { a: n, b: n + 1 }; return o.b - o.a; }
function nested(n) { var o = { a: n, b: [n, n + 2] }; return o.b[1] - o.a; }
function kept(n) { const o = { a: n, b: { c: n } }; o.b.c = o.a + 1; return o; }
function keys(n) { let o = { b: n, a: 1, 7: 2 }; o.z = 3; delete o.a; return Object.keys(o).join(); }
let sum = 0, last = null, text = "";
for (let i = 0; i < 300000; i++) {
  sum += lone(i) + nested(i);
  last = kept(i);
  if (last.b.c !== i + 1 || last.a !== i) throw new Error("kept " + i);
  if (i % 100 === 0) { text = keys(i); if (text !== "7,b,z") throw new Error("keys " + text); }
}
if (sum !== 900000) throw new Error("sum " + sum);
if (Object.getPrototypeOf(last) !== Object.prototype) throw new Error("prototype");
console.log("js hot first literal ok");
