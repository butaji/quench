// A compiled loop is made for the kinds its variables had, and goes back to the interpreter at the same round when one has another kind (qx check at-once).
function same(got, want) { if (!Object.is(got, want)) throw new Error("got " + String(got) + ", want " + String(want)); }
const N = 60000, AT = 50000;
function fors(v) { let s = 0; for (let i = 0; i < N; i++) { if (i === AT) s = v(s); s += 1; } return s; }
function whiles(v) { let s = 0, i = 0; while (i < N) { if (i === AT) s = v(s); s += 1; i++; } return s; }
function dos(v) { let s = 0, i = 0; do { if (i === AT) s = v(s); s += 1; } while (++i < N); return s; }
for (const loop of [fors, whiles, dos]) {
  same(loop((s) => s + 0.5), N + 0.5);
  same(loop((s) => String(s)).length, 5 + N - AT);
  same(loop((s) => ({ valueOf: () => s })), N);
  same(loop((s) => undefined), NaN);
  same(loop((s) => -0), N - AT);
}
function condition(limit) { let i = 0, n = limit; while (n) { i++; n = i === AT ? null : i % 2 ? 0.5 : 1; } return i; }
same(condition(1), AT);
function last(limit) { let i = 0, n = limit; do { i++; n = i === AT ? "" : i % 2 ? 0.5 : 1; } while (n); return i; }
same(last(1), AT);
function labels() {
  let s = 0, i = 0;
  outer: while (i < 600) { i++; let q = 0; do { if (q === 150) continue outer; if (i === 590) { s += 0.25; break outer; } s++; } while (++q < 200); }
  return s;
}
same(labels(), 589 * 150 + 0.25);
function indexes() { const a = [10, 20, 30, 40]; let k = 0.5, i = 0; while (i < N) { k = i % 4 === 3 ? 2 : k + 0.5; if (k > 1000) k = 0.5; i++; } return a[k] + ({ 2: "two" })[k] + new Map([[2, "m"]]).get(k) + JSON.stringify([k]); }
same(indexes(), "30twom[2]");
function throws() { let s = 0, i = 0; try { while (true) { if (i === AT) s = "x"; if (i === AT + 1) throw s; i++; } } catch (e) { return e + i; } }
same(throws(), "x" + (AT + 1));
console.log("js loop leaves ok");
