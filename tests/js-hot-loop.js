// A loop that keeps turning is compiled while it runs: every way out of it, and all its body can reach, stay the same.
function same(got, want, what) { if (got !== want) throw new Error(what + ": got " + got + ", want " + want); }
const N = 200000;
const way = (what, want, run) => { for (let r = 0; r < 3; r++) same(run(), want, what); };

way("while", 19999900000, () => { let i = 0, s = 0; while (i < N) { s += i; i++; } return s; });
way("for", 19999900000, () => { let s = 0; for (let i = 0; i < N; i++) s += i; return s; });
way("return", 150000, () => { for (var i = 0; ; i++) if (i === 150000) return i; });
way("break", 150001, () => { let i = 0; while (true) if (i++ === 150000) break; return i; });
way("continue", 100000, () => { let n = 0; for (let i = 0; i < N; i++) { if (i & 1) continue; n++; } return n; });
way("labels", "150000,3", () => {
  let i, j;
  outer: for (i = 0; i < N; i++) {
    for (j = 0; j < 5; j++) {
      if (j === 1) continue outer;
      if (i === 150000) { j = 3; break outer; }
    }
  }
  return i + "," + j;
});
way("throw", "stop 150000", () => { try { for (let i = 0; i < N; i++) if (i === 150000) throw "stop " + i; } catch (e) { return e; } });
way("finally", "150000 150001", () => {
  let n = 0;
  const f = () => { for (let i = 0; i < N; i++) { try { if (i === 150000) return i; } finally { n++; } } };
  return f() + " " + n;
});
way("float", 100000, () => { let x = 0; for (let i = 0; i < N; i++) x += 0.5; return x; });
way("wide", 2 ** 53, () => { let x = 2 ** 53 - N; for (let i = 0; i < N; i++) x += 1; return x; });
way("kinds change", "string", () => { let x = 0; for (let i = 0; i < N; i++) x = i < 150000 ? x + 1 : "s"; return typeof x; });
way("closures", "0,199999", () => { const fs = []; for (let i = 0; i < N; i++) if (i % 199999 === 0) fs.push(() => i); return fs.map((f) => f()).join(); });
way("generator", 19999900000, () => { function* g() { for (let i = 0; i < N; i++) yield i; } let s = 0; for (const x of g()) s += x; return s; });
way("reach", 200000 * 6 + 2, () => {
  class A { get one() { return 1; } two() { return 2; } }
  class B extends A {
    constructor(n) { super(); this.base = 1; this.made = 0; for (let i = 0; i < N; i++) if (new.target === B) this.made = 1; }
    sum() { let s = 0, i = 0; while (i++ < N) s += this.base + super.one + super.two() + arguments[0]; return s; }
  }
  const b = new B(); return b.sum(2) + b.made * 2;
});
way("objects", "3 100000", () => {
  function P(i) { this.v = i; } P.prototype.get = function () { return this.v; };
  const o = { n: 0 }; let last;
  for (let i = 0; i < N; i++) { const p = new P(i % 4); if (p.get() > 1) o.n++; last = p; }
  P.prototype.get = function () { return 7; };
  return last.v + " " + o.n;
});
way("prototype changes", 150000 + 50000 * 2, () => {
  const proto = { k: 1 }, o = Object.create(proto); let s = 0;
  for (let i = 0; i < N; i++) { if (i === 150000) proto.k = 2; s += o.k; }
  return s;
});
way("own hides prototype", 150000 + 50000 * 5, () => {
  const proto = { k: 1 }, o = Object.create(proto); let s = 0;
  for (let i = 0; i < N; i++) { if (i === 150000) o.k = 5; s += o.k; }
  return s;
});
way("setter appears", "150001 49999", () => {
  let hits = 0; const o = { k: 0 };
  let kept;
  for (let i = 0; i < N; i++) { if (i === 150001) { kept = o.k + 1; Object.defineProperty(o, "k", { set() { hits++; }, get() { return 0; } }); } o.k = i; }
  return kept + " " + hits;
});
way("frozen", 150000, () => { const o = { k: 0 }; for (let i = 0; i < N; i++) { if (i === 150001) Object.freeze(o); o.k = i; } return o.k; });

// The same work twice: a loop with a direct eval in it is never compiled, so the other one must become much faster than it.
function round(n) {
  const start = Date.now();
  let i = 0, a = 1, b = 0;
  while (i < n) { a = (a * 7 + i) % 1009; b = (b + a * 3) % 2003; a = (a + b) % 997; i++; }
  same(a + "," + b, "265,983", "round");
  return Date.now() - start;
}
function slowRound(n) {
  const start = Date.now();
  let i = 0, a = 1, b = 0;
  while (i < n) { a = (a * 7 + i) % 1009; b = (b + a * 3) % 2003; a = (a + b) % 997; i++; if (i < 0) eval(""); }
  same(a + "," + b, "265,983", "slow round");
  return Date.now() - start;
}
function total(run) { let t = 0; for (let k = 0; k < 10; k++) t += run(20000); return t; }
let tries = 0;
while (total(round) * 2 > total(slowRound)) if (++tries === 40) throw new Error("the loop was not compiled");
(typeof print === "function" ? print : console.log)("js loops ok");
