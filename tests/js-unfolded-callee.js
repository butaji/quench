// A compiled caller holds the body of the function it calls; another function
// at the same place, another receiver or another captured value must still be seen.
let out = [];
function counter(start) { let n = start; return { add(k) { n = n + k; return n; }, get(k) { return n + (k || 0); } }; }
function drive(o, rounds) { let s = 0; for (let i = 0; i < rounds; i++) { s = (s + o.add(1) + o.get()) % 1000003; } return s; }
const a = counter(0), b = counter(1000);
for (let r = 0; r < 60; r++) drive(a, 2000);
out.push(a.get(), drive(b, 10), b.get());
a.add = function (k) { return -k; };
out.push(drive(a, 10), a.get());
class P { constructor(x) { this.x = x; } twice() { return this.x + this.x; } plus(y = 5) { return this.x + y; } }
class Q extends P { twice() { return super.twice() + 1; } }
function sum(ps, rounds) { let s = 0; for (let i = 0; i < rounds; i++) { const p = ps[i % ps.length]; s = (s + p.twice() + p.plus()) % 1000003; } return s; }
for (let r = 0; r < 60; r++) sum([new P(3)], 2000);
out.push(sum([new P(3)], 10), sum([new P(3), new Q(4)], 10), sum([new P("a")], 1));
P.prototype.twice = function () { return 100; };
out.push(sum([new P(3)], 10));
const deep = (n) => n < 1 ? 0 : 1 + deep(n - 1);
let t = 0; for (let i = 0; i < 100000; i++) t += deep(3);
out.push(t);
const text = out.join(" ");
console.log(text === "120000 20110 1010 199987 120000 140 160 NaN 1080 300000" ? "ok" : text);
