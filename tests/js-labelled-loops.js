// A loop that jumps by label is compiled while it runs, with the labels it answers to and those around it.
const same = (got, want, what) => { if (got !== want) throw new Error(what + ": " + got + " is not " + want); };
const N = 60000;
function own(n) { let s = 0; outer: for (let i = 0; i < n; i++) { for (let j = 0; j < 8; j++) { if (j === 5) continue outer; if (i === n - 1 && j === 3) break outer; s = (s + i * j) & 1048575; } s = -1; } return s; }
function two(n) { let s = 0, i = 0; a: b: while (i < n) { i++; let j = 0; do { j++; if (j === 3) continue a; if (j === 9) continue b; if (i > n - 2) break a; s = (s + j) & 1048575; } while (j < 9); s = -1; } return s; }
function around(n) { let s = 0; blk: { for (let i = 0; i < n; i++) { if (i === n - 1) break blk; s = (s + i) & 1048575; } s = -1; } return s; }
function inner(n) { let s = 0; next: for (let k = 0; k < 3; k++) { for (let i = 0; ; i++) { if (i === n) continue next; if (k === 2 && i === 7) break next; s = (s + i) & 1048575; } } return s; }
function closed(n) { const fs = []; let s = 0; go: for (let i = 0; i < n; i++) { for (const q of [1, 2, 3]) { if (q === 2) continue go; if (i % 20000 === 0) fs.push(() => i * q); s++; } } return s + ":" + fs.map(f => f()).join(); }
function left(n) { try { x: for (let i = 0; i < n; i++) { do { if (i === n - 1) return i; continue x; } while (true); } } finally { left.done = (left.done || 0) + 1; } return -1; }
function again(n) { let s = 0; l: for (let i = 0; i < n; i++) { switch (i & 3) { case 0: continue l; case 1: s++; break; case 2: s += 2; continue; default: if (i > n - 5) break l; } s++; } return s; }
const plain = f => { let r; for (let i = 0; i < 3; i++) r = f(N); return r; };
const small = f => f(40);
same(plain(own), 472967, "own"); same(small(own), 7527, "own, few rounds");
same(plain(two), 179994, "two"); same(small(two), 114, "two, few rounds");
same(plain(around), 553585, "around"); same(small(around), 741, "around, few rounds");
same(plain(inner), 178613, "inner"); same(small(inner), 1581, "inner, few rounds");
same(plain(closed), "60000:0,20000,40000", "closed"); same(small(closed), "40:0", "closed, few rounds");
same(plain(left), 59999, "left"); same(small(left), 39, "left, few rounds");
same(plain(again), 74999, "again"); same(small(again), 49, "again, few rounds");
same(left.done, 4, "finally");
for (const bad of ["for(;;){ break nowhere }", "for(;;){ continue nowhere }", "a: { for(;;) continue a }", "a: a: for(;;);", "function f(){ x: for(;;) (() => { break x }) }"]) {
  let got = "none"; try { new Function(bad); } catch (e) { got = e.name; } same(got, "SyntaxError", bad);
}
console.log("js labelled loops ok");
