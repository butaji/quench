// for...of over an array, push and array callbacks take short ways: every array and every change of the built-ins answers as the long way does.
function same(got, want) { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); }
const N = 60000, out = [];
const a = Array.from({ length: N }, (_, i) => i);
let s = 0;
for (const x of a) s = (s + x) % 1000003;
out.push(s);
for (const [i, x] of a.entries()) { if (i === N - 9) break; s = (s + i * x) % 1000003; }
for (const i of a.keys()) s = (s + i) % 1000003;
out.push(s);
for (const x of a) { if (x === 40000) a.length = 50000; if (x === 45000) a.push(1); s = x; }
out.push(s, a.length);
let closed = 0;
const own = { [Symbol.iterator]() { let i = 0; return { next: () => ({ done: i === N, value: i++ }), return() { closed++; return {}; } }; } };
for (const x of own) s = x;
out.push(s, closed);
for (const x of own) if (x === N - 2) break;
try { for (const x of own) if (x === N - 2) throw "t" + x; } catch (e) { out.push(e, closed); }
s = 0;
for (const x of new Uint8Array(N).fill(3)) s += x;
for (const c of "ab".repeat(N / 2)) s += c.charCodeAt(0);
for (const x of new Set(a)) s += x & 1;
for (const k of [, 5]) s += k === undefined ? 1 : k;
for (const x of Array.prototype.values.call({ length: 3, 0: 1, 2: 4 })) s += x === undefined ? 100 : x;
out.push(s);
same(out, "964603,442148,1,50001,59999,0,t59998,2,6055111");
{
  // An iterator that is done stays done, and one step may be taken by hand between two rounds.
  const l = [1, 2, 3], it = l[Symbol.iterator](), seen = [];
  for (const x of it) { seen.push(x, it.next().value); l.push(9); if (l.length > 6) break; }
  for (const x of it) seen.push(x);
  l.push(5);
  seen.push(it.next().done);
  same(seen, "1,2,3,9,9,,true");
}
{
  const proto = Object.getPrototypeOf([][Symbol.iterator]()), old = proto.next, ones = new Array(200).fill(1);
  let calls = 0, sum = 0;
  for (const x of ones) { sum += x; if (sum === 10) proto.next = function () { calls++; return old.call(this); }; }
  for (const x of ones) sum += x;
  proto.next = old;
  same([sum, calls], "400,201");
}
{
  const l = [];
  let last = 0;
  for (let i = 0; i < 70000; i++) last = l.push(i);
  same([last, l.length, l[69999], l.push(), l.push(1, 2, 3), l[70002]], "70000,70000,69999,70000,70003,3");
  const why = (f) => { try { return f(); } catch (e) { return e.name; } };
  const frozen = Object.freeze([1]), sealed = Object.preventExtensions([1]), fixed = Object.defineProperty([1], "length", { writable: false });
  same([why(() => frozen.push(1)), why(() => sealed.push(1)), sealed.length, why(() => fixed.push(1)), fixed.length], "TypeError,TypeError,1,TypeError,1");
  const far = [1]; far.length = 4294967295;
  same([why(() => far.push(7)), far.length, far[4294967295]], "RangeError,4294967295,7");
  const holes = [, , 3]; holes.length = 100; holes.push(4);
  same([holes.length, holes[100], 50 in holes], "101,4,false");
  class Own extends Array { push(...xs) { return super.push(...xs.map((x) => x * 2)); } }
  const o = new Own(); o.push(1, 2);
  same([o.length, o[1], Array.prototype.push.call({ length: 2 }, 1)], "2,4,3");
  let caught = 0;
  Object.defineProperty(Array.prototype, 3, { set(v) { caught = v; }, configurable: true });
  const three = [1, 2, 3]; three.push(8);
  delete Array.prototype[3];
  same([caught, three.length, 3 in three], "8,4,false");
}
{
  const seen = [];
  [5, , 7].forEach(function (v, i, all) { "use strict"; seen.push(v, i, all.length, this, arguments.length); }, 4);
  same(seen, "5,0,3,4,3,7,2,3,4,3");
  same([1, 2, 3].reduce(function (acc, v, i, all) { return acc + v * i + all.length + arguments.length; }, 0), 29);
}
{
  const o = {}, eq = [null, undefined, true, false, 0, NaN, 1.5, "ab", "a" + "bc".slice(0, 1), 10n, o, Symbol.iterator];
  let hits = 0;
  for (let r = 0; r < 3000; r++) for (const x of eq) for (const y of eq) if (x === y) hits++;
  same(hits, 39000);
}
console.log("js iterate ok");
