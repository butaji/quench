const out = [];
const m = new Map([[1, "a"], [NaN, "n"], [-0, "z"]]);
const copy = new Map(m); copy.set("new", 1);
out.push([...copy].join(";"), m.size, copy.size, Object.is([...copy.keys()][2], -0));
const holes = new Set(); for (let i = 0; i < 30; i++) holes.add(i); for (let i = 0; i < 30; i += 3) holes.delete(i);
const hc = new Set(holes); hc.add(0); out.push([...hc].join(), hc.size, holes.size);
out.push([...new Set("hello")].join(""), Array.from("a\u{1F600}b").length, [...new Map([[1, 2]])].join());
const calls = []; const set = Map.prototype.set;
Map.prototype.set = function (k, v) { calls.push(k); return set.call(this, k, v); };
out.push(new Map(new Map([[1, 2], [3, 4]])).size, calls.join()); Map.prototype.set = set;
const next = Object.getPrototypeOf(new Set()[Symbol.iterator]()).next; let steps = 0;
Object.getPrototypeOf(new Set()[Symbol.iterator]()).next = function () { steps++; return next.call(this); };
out.push(new Set(new Set([1, 2])).size, [...new Set([1])].length, steps);
Object.getPrototypeOf(new Set()[Symbol.iterator]()).next = next;
const iterator = String.prototype[Symbol.iterator];
String.prototype[Symbol.iterator] = function* () { yield "X"; };
out.push([...new Set("ab")].join(""), Array.from("ab").join(""));
String.prototype[Symbol.iterator] = iterator;
const own = new Set([1, 2]); own[Symbol.iterator] = function* () { yield "own"; };
out.push([...own].join(), [...new Set(own)].join());
const seen = []; const growing = new Set([1]); for (const v of growing) { seen.push(v); if (v < 4) growing.add(v + 1); }
out.push(seen.join(""));
const mm = new Map([[1, 1], [2, 2], [3, 3]]); const e = []; for (const [k] of mm) { e.push(k); if (k === 1) mm.delete(2); }
out.push(e.join(""));
print(out.join(" | "));
// expect: 1,a;NaN,n;0,z;new,1 | 3 | 4 | false | 1,2,4,5,7,8,10,11,13,14,16,17,19,20,22,23,25,26,28,29,0 | 21 | 20 | helo | 3 | 1,2 | 2 | 1,3,1,3 | 2 | 1 | 5 | X | X | own | own | 1234 | 13
