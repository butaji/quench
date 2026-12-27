// Map and Set keys: every kind of key, growth, deletes and many keys whose hashes are close.
const assert = (ok, what) => { if (!ok) throw new Error(what); };
const o = {}, f = () => 1, s = Symbol("s"), big = 10n ** 30n;
const keys = [0, 1, -1, 1.5, NaN, Infinity, 2 ** 53, 2 ** 47, -(2 ** 47), "", "0", "a", "é", "x".repeat(300), null, undefined, true, false, o, f, s, big, 7n];
const m = new Map(), t = new Set();
keys.forEach((k, i) => { assert(m.set(k, i) === m, "set returns the map"); assert(t.add(k) === t, "add returns the set"); });
assert(m.size === keys.length && t.size === keys.length, "sizes");
keys.forEach((k, i) => assert(m.get(k) === i && m.has(k) && t.has(k), "key " + i));
assert(m.get(-0) === 0 && Object.is([...new Set([-0])][0], 0), "minus zero");
assert(m.get("x".repeat(150) + "x".repeat(150)) === 13 && m.get("" + "a") === 11, "joined text");
assert(m.get(10n ** 30n) === 21 && m.get(BigInt(7)) === 22, "bigints by value");
assert(m.get("1") === undefined && m.get({}) === undefined && m.get(Symbol("s")) === undefined, "missing");
const n = new Map();
for (let i = 0; i < 70000; i++) { n.set(i * 65536, i); n.set("k" + i, -i); }
let bad = 0;
for (let i = 0; i < 70000; i++) if (n.get(i * 65536) !== i || n.get("k" + i) !== -i) bad++;
for (let i = 0; i < 70000; i += 2) if (!n.delete("k" + i) || n.delete("k" + i)) bad++;
for (let i = 0; i < 70000; i++) if (n.has("k" + i) !== (i % 2 === 1)) bad++;
for (let i = 0; i < 70000; i += 2) n.set("k" + i, i);
assert(bad === 0 && n.size === 140000 && n.get("k69998") === 69998, "many keys");
// Equal low hash bits force the overflow tree through growth and reinsertion.
for (const step of [1, -1, 37]) {
  const crowded = new Map();
  for (let i = 0; i < 128; i++) {
    const j = (i * step) & 127;
    crowded.set(j * 65537, j);
  }
  for (let j = 0; j < 128; j += 3) assert(crowded.delete(j * 65537), "remove overflow key");
  for (let j = 0; j < 128; j += 3) crowded.set(j * 65537, j + 1);
  assert(crowded.size === 128, "overflow size");
  for (let j = 0; j < 128; j++)
    assert(crowded.get(j * 65537) === (j % 3 === 0 ? j + 1 : j), "overflow lookup");
}
const seen = []; const w = new Map([[1, 1], [2, 2], [3, 3]]);
for (const [k] of w) { seen.push(k); if (k === 1) { w.delete(2); w.set(4, 4); } }
assert(seen.join() === "1,3,4", "changes while walking");
for (const [run, self] of [[Map.prototype.get, t], [Map.prototype.set, {}], [Set.prototype.add, m], [Set.prototype.has, 1], [Map.prototype.has, "a"]]) {
  let threw = false; try { run.call(self, 1, 2); } catch (e) { threw = e instanceof TypeError; } assert(threw, "wrong receiver");
}
console.log("ok");
