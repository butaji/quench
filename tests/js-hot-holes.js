// a loop over a list with holes, called from another function: the fast version of the loop gives up at each item that isn't false
function Walk(m) { this.m = m; this.p = 0; this.f = null; this.c = null; }
Walk.prototype = {
  has: function () {
    if (this.f) return true;
    while (this.p < this.m.d.length) { if (!this.m.d[this.p]) this.p++; else return true; }
    return false;
  },
  step: function () {
    if (!this.has()) throw new Error("nothing left");
    if (!this.f) { this.c = this.m.d[this.p++]; this.f = this.c.n; return; }
    this.c = this.f; this.f = this.f.n;
  }
};
const N = 131072;
function made() { const d = new Array(N); for (let i = 0; i < 90000; i++) d[(i * 7) & (N - 1)] = { n: null }; return { d: d }; }
function run() { let n = 0; for (const w = new Walk(made()); w.has();) { w.step(); n++; } return n; }
let wrong = 0;
for (let q = 0; q < 15; q++) if (run() !== 90000) wrong++;
console.log(wrong === 0 ? "ok" : "wrong " + wrong);
