// Element reads and writes of every typed array kind: values, edges, and buffers that change under the view.
const same = (what, got, want) => { if (!Object.is(got, want)) throw new Error(what + ": " + String(got) + ", not " + String(want)); };
const get = (a, i) => a[i], put = (a, i, x) => (a[i] = x);
const kinds = [
  [Int8Array, 200, -56], [Uint8Array, 300, 44], [Uint8ClampedArray, 300, 255], [Int16Array, 40000, -25536], [Uint16Array, -1, 65535],
  [Int32Array, 4294967295, -1], [Int32Array, 2 ** 40 + 5, 5], [Uint32Array, -2, 4294967294], [Float32Array, 16777217, 16777216],
  [Float64Array, 9007199254740991, 9007199254740991], [Float64Array, -0, -0], [Int32Array, -0, 0], [Int32Array, 1.9, 1], [Uint8Array, NaN, 0], [Float32Array, 0.1, Math.fround(0.1)],
];
for (let round = 0; round < 40; round++) for (const [K, x, want] of kinds) {
  const a = new K(3);
  same(K.name + " gives back what was assigned", put(a, 1, x), x);
  same(K.name, get(a, 1), want);
  same(K.name + " neighbour before", get(a, 0), 0);
  same(K.name + " neighbour after", get(a, 2), 0);
  same(K.name + " past the end", get(a, 3), undefined);
  same(K.name + " before the start", get(a, -1), undefined);
  put(a, 3, 1); put(a, -1, 1);
  same(K.name + " keeps its length", Object.keys(a).length, 3);
}
const big = new BigInt64Array(2); put(big, 1, -5n); same("BigInt64Array", get(big, 1), -5n);
let threw = false; try { put(big, 0, 1); } catch (e) { threw = e instanceof TypeError; } same("a number into BigInt64Array", threw, true);
const buf = new ArrayBuffer(16), all = new Uint8Array(buf), at4 = new Int32Array(buf, 4, 2);
put(at4, 0, 0x01020304); same("an offset view, low byte", get(all, 4), 4); same("an offset view, high byte", get(all, 7), 1); put(all, 11, 128); same("sign from the last byte", get(at4, 1), -2147483648);
const room = new ArrayBuffer(8, { maxByteLength: 16 }), fixed = new Int32Array(room, 4, 1), open = new Int32Array(room);
put(fixed, 0, 7); same("a view on a growing buffer", get(open, 1), 7);
room.resize(16); put(open, 3, 9); same("after growing", get(open, 3), 9);
room.resize(4); same("a fixed view cut off", get(fixed, 0), undefined); put(fixed, 0, 1); same("an open view cut short", get(open, 1), undefined); same("what is left", get(open, 0), 0);
const gone = new Int32Array(new ArrayBuffer(8)); put(gone, 0, 3); gone.buffer.transfer(); same("a detached buffer", get(gone, 0), undefined); same("writing to a detached buffer", put(gone, 0, 5), 5);
class Sub extends Int32Array {} const sub = new Sub(2); put(sub, 0, 11); same("a subclass", get(sub, 0), 11);
let order = ""; put(new Int32Array(1), (order += "k", 5), { valueOf() { order += "v"; return 1; } }); same("a value converts even when out of range", order, "kv");
Object.prototype[7] = "up"; same("no look up the prototype", get(new Int32Array(2), 7), undefined); delete Object.prototype[7];
console.log("ok");
