// A loop that appends to an array compiles to one loop. What changes the array's own rules must still be seen, also in the middle of the loop.
const same = (got, want, what) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) throw new Error(what + ": " + a + ", not " + b); };
const thrown = f => { try { f(); return "none"; } catch (e) { return e.constructor.name; } };
function fill(a, from, to) { for (let i = from; i < to; i++) a[i] = (i + 1) * 2; return a; }
function strict(a, from, to) { "use strict"; for (let i = from; i < to; i++) a[i] = i; return a; }
function sum(a, from, to) { let s = 0; for (let i = from; i < to; i++) s += a[i]; return s; }
function meet(a, n, at, act) { for (let i = 0; i < n; i++) { if (i === at) act(a); a[i] = i; } return a; }
for (let k = 0; k < 60; k++) { fill([], 0, 2000); strict([], 0, 2000); sum(fill([], 0, 500), 0, 500); meet([], 500, -1, 0); }

same(fill([], 0, 5), [2, 4, 6, 8, 10], "append from empty");
same(fill([7, 7], 1, 4), [7, 4, 6, 8], "overwrite, then append");
let a = fill([1], 4, 6); same([a.length, 1 in a, 3 in a, a[4], a[5]], [6, false, false, 10, 12], "append past the end leaves holes");
fill(a, 1, 3); same([a.length, 1 in a, 3 in a], [6, true, false], "a hole filled does not move the length");
a = []; a.length = 3; fill(a, 0, 5); same(a, [2, 4, 6, 8, 10], "holes below the length, then append");
a = fill([], -2, 2); same([a.length, a[-2], a[-1], a[0], a[1]], [2, -2, 0, 2, 4], "an index below zero is a name");
a = fill([], 0, 3000); a.length = 10; fill(a, 10, 12); same([a.length, a[11], a[12]], [12, 24, null], "append after a cut");
a = fill([], 0.5, 3); same([a.length, a[0.5], a[2.5]], [0, 3, 7], "an index between two numbers is a name");
a = fill([], 4294967294, 4294967297); same([a.length, a[4294967294], a[4294967296]], [4294967295, 8589934590, 8589934594], "the largest index");

for (const [name, shut, left] of [["frozen", Object.freeze, [1, 2]], ["sealed", Object.seal, [0, 1]], ["not extensible", Object.preventExtensions, [0, 1]]]) {
  same(fill(shut([1, 2]), 2, 4), [1, 2], name + ", quiet");
  same(thrown(() => strict(shut([1, 2]), 0, 4)), "TypeError", name + ", strict");
  const b = shut([1, 2]); thrown(() => strict(b, 0, 4)); same(b, left, name + ", what is left");
}
a = [1, 2]; Object.defineProperty(a, "length", { writable: false }); same([fill(a, 0, 4), thrown(() => strict(a, 2, 4))], [[2, 4], "TypeError"], "a length that can't be written");
a = meet([], 6, 3, Object.freeze); same(a, [0, 1, 2], "frozen in the middle of the loop");
a = meet([], 4, 2, x => { x.length = 0; }); same([a.length, 0 in a, a[2], a[3]], [4, false, 2, 3], "cut in the middle of the loop");
a = meet([], 5, 2, x => { x.push(8, 9); }); same(a, [0, 1, 2, 3, 4], "grown in the middle of the loop");

const seen = [];
Object.defineProperty(Array.prototype, 3, { set(v) { seen.push(v); }, get() { return "up"; }, configurable: true });
a = strict([], 0, 5); same([a.length, 3 in a, Object.hasOwn(a, 3), seen], [5, true, false, [3]], "a setter on the prototype");
delete Array.prototype[3];
a = meet([], 5, 2, () => Object.defineProperty(Object.prototype, 4, { set(v) { seen.push(-v); }, configurable: true })); same([a.length, seen], [4, [3, -4]], "a setter that comes in the middle of the loop");
delete Object.prototype[4];
class Own extends Array { set 1(v) { seen.push("own" + v); } } a = strict(new Own(), 0, 3); same([a.length, seen.at(-1), Object.hasOwn(a, 1)], [3, "own1", false], "a setter of a subclass");
a = strict(Object.setPrototypeOf([], null), 0, 3); same([a.length, a[2]], [3, 2], "no prototype");
a = strict(Object.setPrototypeOf([], new Proxy({}, { set(t, k, v, r) { seen.push(k); return Reflect.defineProperty(r, k, { value: v, writable: true, enumerable: true, configurable: true }); } })), 0, 2);
same([a.length, seen.slice(-2)], [2, ["0", "1"]], "a proxy above the array");
same(strict(new Uint8Array(3), 0, 5), { 0: 0, 1: 1, 2: 2 }, "a typed array does not grow");
same(strict({}, 0, 3), { 0: 0, 1: 1, 2: 2 }, "a plain object");
same(sum([1, 2.5, 3], 0, 3), 6.5, "a sum with a fraction"); same(String(sum([1, , 3], 0, 3)), "NaN", "a hole in a sum"); same(sum([1, "x"], 0, 2), "1x", "a text in a sum");
console.log("js array append ok");
