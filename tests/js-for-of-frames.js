// for-of beside other loops, with labels, closures, early ends and texts that are known at build time.
const out=[];
for (const x of [1,2,3]) out.push(() => x);
console.log(out.map(f => f()).join());
try { for (const y of [y]) ; } catch (e) { console.log(e.name, e.message); }
let n = 0; outer: for (const a of [1,2,3]) { for (const b of 'ab') { if (a === 2) continue outer; if (a === 3) break outer; n += a + b.length; } }
console.log(n);
function* g() { try { yield 1; yield 2; } finally { console.log('closed'); } }
for (let z of g()) { z += 1; console.log(z); break; }
try { for (const q of g()) { throw new Error('x' + q); } } catch (e) { console.log(e.message); }
function f(xs) { let s = 0; for (const x of xs) { for (let i = 0; i < x; i++) { const d = i * x; s += d; } } return s; }
console.log(f([1,2,3,4]), f(new Set([3,4])));
for (const [k, v] of new Map([['a', 1], ['b', 2]])) { const w = k + v; console.log(w); }
for (const c of [1, , 3]) console.log(c);
for (var h of [7]) ; console.log(h);
const r = []; for (let i of [1,2]) { r.push(() => i++); } console.log(r[0](), r[0](), r[1]());
const [a,b]='xy'; console.log(a,b); let t = ''; for (const x of 'añ') t += x + '.'; console.log(t); for (const [k] of ['pq']) console.log(k);
