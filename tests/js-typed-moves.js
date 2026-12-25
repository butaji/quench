// Whole ranges of bytes are moved at once: every overlap, length and element size gives what one element at a time gives.
const show = (a) => Array.from(a).join(' '), seq = (T, n) => T.from({ length: n }, (_, i) => T === BigInt64Array ? BigInt(i * 3 - 7) : i * 3 - 7);
const same = (a, b) => a.length === b.length && a.every((v, i) => Object.is(v, b[i]));
const kinds = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array];
let bad = 0;
for (const T of kinds) for (const n of [0, 1, 2, 7, 8, 9, 17, 31]) for (const from of [0, 1, 5, 9]) for (const to of [0, 1, 3, 8, 9]) {
  const a = seq(T, 48), list = Array.from(a), want = list.slice(); for (let i = 0; i < n; i++) want[to + i] = list[from + i];
  const w = T.from(want), b = a.slice(); b.copyWithin(to, from, from + n); if (!same(b, w)) bad++;
  const c = a.slice(); c.set(c.subarray(from, from + n), to); if (!same(c, w)) bad++;
  const d = a.slice(); d.set(a.subarray(from, from + n), to); if (!same(d, w)) bad++;
  const e = a.slice(), x = T === BigInt64Array ? -5n : -5, f = list.slice().fill(x, from, from + n); e.fill(x, from, from + n); if (!same(e, T.from(f))) bad++;
}
console.log('wrong', bad);
for (const T of kinds) if (T !== BigInt64Array) for (const U of kinds) if (U !== BigInt64Array) { const s = U.from([1, 300, -2, 70000, 0]); console.log(T.name, U.name, show(new T(s)), show(new T(7).fill(300.7))); }
for (const f of [() => new Uint8Array(new BigInt64Array(1)), () => new Uint8Array(3).set(new Uint8Array(4)), () => new Uint8Array(3).set(new Uint8Array(3), 1), () => new BigInt64Array(2).fill(1)]) try { console.log(f()); } catch (e) { console.log(e.name); }
const u = Uint8Array.from([5, 6, 7, 6, 255, 0]);
for (const v of [5, 6, 255, 0, 256, -1, 6.5, NaN, '6', undefined]) console.log(v, u.indexOf(v), u.indexOf(v, 2), u.indexOf(v, -2), u.includes(v), u.subarray(1, 4).indexOf(v), u.subarray(1, 4).includes(v), u.lastIndexOf(v));
console.log(new Int8Array([-1, 2]).indexOf(-1), new Int8Array([-1, 2]).indexOf(255), new Uint8ClampedArray([255]).indexOf(255));
const shared = new ArrayBuffer(16), p = new Uint8Array(shared), q = new Uint16Array(shared, 0, 4); for (let i = 0; i < 16; i++) p[i] = i; p.set(q, 1); console.log(show(p)); new Uint16Array(shared).set(p.subarray(0, 8)); console.log(show(p));
const r = new ArrayBuffer(8, { maxByteLength: 16 }), rv = new Uint8Array(r); rv.fill({ valueOf() { r.resize(4); return 9; } }); console.log(show(rv)); r.resize(12); console.log(show(rv)); rv.copyWithin(4, 0); console.log(show(rv));
const g = new ArrayBuffer(4), gv = new Uint8Array(g); console.log(gv.indexOf(0, { valueOf() { g.transfer(); return 0; } }), gv.length);
if (typeof Buffer !== 'undefined') {
  const b = Buffer.from('abcabcabd—abc'); for (const v of ['a', 'abc', 'abd', 'zz', '', '—', 99, Buffer.from('ca')]) console.log(String(v), b.indexOf(v), b.indexOf(v, 1), b.indexOf(v, -4), b.lastIndexOf(v), b.includes(v));
  for (const n of [0, 1, 2, 5, 11]) console.log(Buffer.alloc(n, 'abc').toString(), Buffer.alloc(n, 'é').toString('hex'), Buffer.alloc(9, 120).fill('ab', 2, 7).toString());
  console.log(Buffer.from('abab', 'utf16le').indexOf('b', 0, 'utf16le'), Buffer.concat([Buffer.from('ab'), Buffer.from('c')]).toString());
}
