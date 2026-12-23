// A mark opened inside a resumed generator, async function or loop keeps the reader it replaces through a collection.
"use strict";
function gc() { let o = null; for (let i = 0; i < 80000; i++) o = { i, next: o }; return o.i; }
function use() { return [1, 2].map(x => x).length + new Error("e").message.length + JSON.parse("[1]").length + [..."ab"].length; }
function* body() {
  let n = 0;
  for (let i = 0; i < 4; i++) {
    yield i;
    try { gc(); n += use(); } finally { gc(); }
    gc(); n += use();
    try { gc(); throw new TypeError("t"); } catch (e) { gc(); n += e instanceof TypeError ? use() : 0; }
    gc(); n += use();
  }
  return n;
}
function start() { return body(); }
const g = start();
let sum = 0;
for (let s = g.next(); !s.done; s = g.next()) { try { gc(); sum += s.value + use(); } catch (e) { sum = -1e9; } }
const it = { [Symbol.iterator]() { let k = 0; return { next() { gc(); return { value: k, done: k++ > 2 }; }, return() { gc(); return {}; } }; } };
for (const v of it) { gc(); if (v == 2) break; sum += v + use(); }
async function aw() { let m = 0; for (let i = 0; i < 3; i++) { try { await null; gc(); throw i; } catch (e) { gc(); m += use(); } finally { await null; gc(); m += use(); } } return m; }
function kick() { return aw(); }
const p = kick();
if (sum < 0) print(start.caller);
p.then(m => { gc(); print(sum === 43 && m === 36 ? "ok" : "wrong " + sum + " " + m); });
