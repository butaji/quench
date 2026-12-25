// A function with more property places than a call can pass: it has to be compiled, and to give the same answers after.
let src = "let n = 0; for (let i = 0; i < 3; i++) { try { switch (o.k0) { case 0: n += o.k1; break; default: n -= 1; }";
for (let i = 0; i < 90; i++) src += "n = (n + o.k" + i + " * " + (i % 7 + 1) + ") | 0;";
src += "} finally { n = (n + o.k5) | 0; } } return n;";
const wide = new Function("o", src);
const make = () => { const o = {}; for (let i = 0; i < 90; i++) o["k" + i] = i; return o; };
const want = wide(make());
let bad = 0;
for (const t = Date.now(); Date.now() - t < 2500;) if (wide(make()) !== want) bad++;
console.log(bad === 0 ? "js hot wide ok" : "js hot wide FAILED " + bad);
