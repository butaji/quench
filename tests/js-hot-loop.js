// A loop that keeps running goes on in compiled code between two rounds: every answer stays the same.
const N = 60000;
function same(got, want) { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); }
const fs = [];
for (let i = 0; i < N; i++) { if (i % 10000 === 0) fs.push(() => i); if (i % 2) continue; if (i > 50000) break; }
same(fs.map((f) => f()), "0,10000,20000,30000,40000,50000");
const pairs = [];
for (let i = 0, j = N; i < j; i++, j--) pairs.push(() => i + j);
same([pairs.length, pairs[0](), pairs[20000]()], "30000,60000,60000");
function found(n) { for (let i = 0; ; i++) if (i === n) return { at: i }; }
same(found(50000).at, 50000);
function thrown(n) { try { for (let i = 0; i < 2 * n; i++) if (i === n) throw new Error("at " + i); } catch (e) { return e.message; } }
same(thrown(30000), "at 30000");
let i = 0, sum = 0;
do { sum += i; if (i % 3 === 0) { i++; continue; } i++; } while (i < N);
same([sum, i], "1799970000,60000");
let turns = 0;
while (true) if (++turns > N) break;
same(turns, 60001);
let left = 0;
outer: for (let a = 0; a < 300; a++) for (let b = 0; b < 300; b++) { left++; if (b === 200) continue outer; if (a === 250) break outer; }
same(left, 50251);
function* twice(n) { for (let k = 0; k < n; k++) yield k * 2; }
let all = 0;
for (const x of twice(N)) all += x;
same(all, 3599940000);
class Flip { #bit = 1; static step = 5; run() { let q = 0; for (let k = 0; k < N; k++) { q += this.#bit + Flip.step; this.#bit ^= 1; } return q; } }
same(new Flip().run(), 330000);
let text = "";
for (let k = 0; k < N; k++) if (k % 20000 === 0) text += eval("k + 1") + ",";
same(text, "1,20001,40001,");
const summed = "(function (rounds) { const start = Date.now(); let s = 0; for (let i = 0; i < rounds; i++) s = (s + i) & 1048575; return Date.now() - start; })";
let cold = 0;
for (let k = 0; k < 20; k++) cold += eval(summed)(20000);
const hot = eval(summed)(20000000);
if (hot > cold * 25) throw new Error("the loop was not compiled: " + hot + " ms for fifty times the work of " + cold + " ms");
console.log("js loops hand over ok");
