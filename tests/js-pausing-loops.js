// A loop that yields or awaits is compiled like any other, and pauses, returns, throws and nested runs stay the same.
const N = 60000, line = (...a) => console.log(...a);
function* count(n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + i * 3) & 1048575; if ((i & 4095) === 0) s ^= (yield s) | 0; } return s; }
let g = count(N), r = g.next(), h = 0, k = 0; while (!r.done) { h = (h * 31 + r.value) | 0; r = g.next(k++); } line("gen", h, r.value, k);
function* two(n) { let a = 0; while (a < n) { a++; if (a % 1000 === 0) yield a; } }
const x = two(N), y = two(N); let m = 0; for (;;) { const p = x.next(), q = y.next(); if (p.done) break; m += p.value * 2 - (q.value | 0); if (p.value % 3000 === 0) y.next(); } line("interleaved", m);
function* nested(d) { let i = 0; do { if (i % 500 === 0) { if (d > 0) yield* nested(d - 1); yield d * 10 + i / 500; } i++; } while (i < 5000); }
let z = 0; for (const v of nested(3)) z = (z * 7 + v) | 0; line("nested", z);
function* leaves() { let i = 0; const seen = []; try { for (; ; i++) { if (i % 2000 === 0) { try { yield i; } catch (e) { seen.push(e + i); } finally { seen.push(i); } } } } finally { line("left", i, seen.join()); } }
g = leaves(); for (let i = 0; i < 20; i++) g.next(); line(g.throw("t").value, g.return(5).value, g.next().done);
function* early() { let i = 0, s = "a"; while (true) { i++; if (i % 1500 === 0) yield s + i; } }
g = early(); for (let i = 0; i < 30; i++) r = g.next(); line(r.value, g.return("end").value, g.next().value);
function* labelled() { let c = 0; outer: for (let i = 0; i < 400; i++) { for (let j = 0; j < 400; j++) { c++; if (j === i) continue outer; if (c % 9973 === 0) yield c; if (c > 70000) break outer; } } return c; }
g = labelled(); h = 0; while (!(r = g.next()).done) h += r.value; line("labels", h, r.value);
function* closures() { const fs = []; for (let i = 0; i < N; i++) { if (i % 10000 === 0) { fs.push(() => i); yield fs.length; } } return fs.map((f) => f()).join(); }
g = closures(); while (!(r = g.next()).done); line("closures", r.value);
class T { #n = 0; *walk(s) { let i = 0; while (i < s.length) { if (s.charCodeAt(i) === 32) { this.#n++; yield i; } i++; } return this.#n; } }
class U extends T { name() { return "u"; } *walk(s) { let i = 0; while (i < 20000) { i++; if (i % 10000 === 0) yield* super.walk(s); } return new.target; } }
line("class", [...new U().walk("ab cd e ".repeat(5))].length, [...new T().walk("a b".repeat(9000))].length);
function* mixed(n) { let s = 0, u = 1; for (let i = 0; i < n; i++) { s += u; if (i % 7000 === 6999) u = yield s; } return s; }
for (const send of [[1, 2, 0.5, 3, 1.25], [1, 1, 1, "x", 2], [2, undefined, 1, 1, null], [0.5, 1, 7n]]) { g = mixed(N); r = g.next(); k = 0; const out = []; try { while (!r.done) { out.push(String(r.value).length, String(r.value).slice(0, 12)); r = g.next(send[k++ % send.length]); } out.push(String(r.value).slice(-9)); } catch (e) { out.push(e.name); } line("mixed", out.join()); }
async function sums(n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + i) | 0; if (i % 4096 === 0) s += await (i & 7); } return s; }
async function* ticks(n) { let i = 0; while (i < n) { if (i % 5000 === 0) { const v = await (Promise.resolve(i)); yield (v + 1); } i++; } }
var await = undefined; function plain(n) { let s = 0; const later = []; for (let i = 0; i < n; i++) { if (i % 20000 === 0) later.push(async () => { for (let j = 0; j < 3; j++) await (j); return i; }); s += i; } return Promise.all(later.map((f) => f())).then((a) => a.join() + " " + s); }
async function fails(n) { for (let i = 0; i < n; i++) { if (i === n - 1) await (Promise.reject(new Error("at " + i))); } }
(async () => {
  line("async", await sums(N)); let t = 0; for await (const v of ticks(N)) t += v; line("async gen", t);
  line("plain", await plain(N)); try { await fails(N); } catch (e) { line(e.message); }
  let w = 0; for (let i = 0; i < 9; i++) for await (const v of [i, Promise.resolve(2)]) w += v; line("for await", w);
})();
