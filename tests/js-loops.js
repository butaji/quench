// Every kind of loop gives the same answers when it is compiled at its first round (qx check at-once).
function same(got, want) { if (got !== want) throw new Error("got " + got + ", want " + want); }
const N = 60000;
function whiles() { let i = 0, s = 0; while (i < N) { if (i % 3 === 0) { i += 2; continue; } s += i++; } return s; }
function dos() { let i = 0, s = 0; do { s += i % 7; } while (++i < N); return s; }
function returns() { for (let i = 0; ; i++) if (i === N) return i; }
function labels() {
  let c = 0;
  outer: for (let i = 0; i < 400; i++) for (let j = 0; j < 400; j++) { if (j > i) continue outer; if (i === 390) break outer; c++; }
  return c;
}
function throws() { try { for (let i = 0; ; i++) if (i === N) throw i; } catch (e) { return e; } finally { same(typeof N, "number"); } }
function closures() { const fs = []; for (let i = 0; i < N; i++) if (i % 20000 === 0) fs.push(() => i); return fs.map((f) => f()).join(); }
function evals() { let hidden = 1; for (var i = 0; i < N; i++) if (i % 30000 === 29999) eval("hidden += i"); return hidden; }
function owns(a) { let s = 0; for (let i = 0; i < N; i++) s += arguments[0] + this.k + a; return s; }
class Box { #v = 0; fill() { for (let i = 0; i < N; i++) this.#v += 2; return this.#v; } }
function strings() { let s = ""; for (let i = 0; i < N; i++) s += String.fromCharCode(97 + i % 26); return s.length + s.slice(-3); }
for (let r = 0; r < 2; r++) {
  same(whiles(), 600010000);
  same(dos(), 179994);
  same(returns(), N);
  same(labels(), 76245);
  same(throws(), N);
  same(closures(), "0,20000,40000");
  same(evals(), 89999);
  same(owns.call({ k: 1 }, 2), 300000);
  same(new Box().fill(), 120000);
  same(strings(), "60000pqr");
}
console.log("js loops ok");
