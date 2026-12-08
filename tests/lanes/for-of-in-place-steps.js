'use strict';
const out = [];
function sum(xs) { let s = 0; for (const v of xs) s += v === undefined ? 100 : (typeof v === 'number' ? v : String(v).length); return s; }
function hot(f) { let r; for (let i = 0; i < 3000; i++) r = f(i); return r; }
out.push(hot(() => sum([1, 2, 3])));
out.push(hot(() => { const a = [1, , 3]; return sum(a); }));
out.push(hot(() => sum(new Map([[1, 2], [3, 4]]).values()) + sum(new Set([5, 6]))));
out.push(hot(() => sum('héllo😀')));
out.push(hot(() => { let s = ''; for (const [k, v] of new Map([['a', 1], ['b', 2]])) s += k + v; return s; }));
out.push(hot(() => { let s = 0; for (const [i, v] of [7, 8].entries()) s += i * v; for (const k of [9, 9, 9].keys()) s += k; return s; }));
out.push(hot((i) => { const a = [1, 2, 3, 4]; let s = 0; for (const v of a) { if (i & 1) a.pop(); else if (a.length < 8) a.push(v); s += v; } return s; }));
out.push(hot(() => { const a = [1, 2]; const it = a[Symbol.iterator](); for (const v of it) { if (v === 1) break; } return [...it].join(); }));
out.push(hot(() => { function f() { return sum(arguments); } return f(1, 2, 3); }));
out.push(hot(() => sum(new Float64Array([0.5, 1.5]))));
out.push(hot(() => { const [a, b, ...c] = [1, 2, 3, 4]; return a + b + c.length; }));
let closes = 0;
const custom = { [Symbol.iterator]() { let n = 0; return { next() { return { value: n++, done: n > 5 }; }, return() { closes++; return {}; } }; } };
out.push(hot(() => { let s = 0; for (const v of custom) { if (v === 2) break; s += v; } return s; }), closes);
// Patched next and a prototype-filled hole, after the steps warmed up.
Array.prototype[1] = 50;
out.push(hot(() => sum([1, , 3])));
delete Array.prototype[1];
const proto = Object.getPrototypeOf([][Symbol.iterator]()); const next = proto.next; let calls = 0;
proto.next = function () { calls++; return next.call(this); };
out.push(hot(() => sum([1, 2])), calls);
proto.next = next;
out.push(hot(() => sum([4, 5])), calls);
function* g() { yield 1; yield 2; } out.push(hot(() => sum(g())));
let thrown = ''; try { for (const v of [1, 2]) throw new Error('t' + v); } catch (e) { thrown = e.message; } out.push(thrown);
// A closure-making function's loop iterators and pending `finally` completion are frame temporaries.
function framed(list) {
  const twice = list.map((v) => v * 2); let s = 0;
  for (let j = 0; j < 2; j++) for (const x of twice) s += x;
  try { for (const y of list) { if (y > 2) break; s += y; } } finally { s += 100; }
  return s;
}
out.push(hot(() => framed([1, 2, 3])));
// Encoded backings (doubles, narrow arrays) and arrays of arrays, warmed.
out.push(hot(() => { let s = 0; for (const d of [1.5, 2.25, -0.5]) s += d; return s; }));
out.push(hot(() => { let s = ''; for (const [k, v] of Object.entries({ p: 1, q: 2 })) s += k + v; return s; }));
console.log(out.join(' '));
