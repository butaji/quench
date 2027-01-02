// Typed arrays, ArrayBuffer and DataView.
const show = (...a) => console.log(a.map(x => x !== null && typeof x === 'object' ? x.constructor.name + '(' + x.length + ')[' + Array.from(x).join(' ') + ']' : Object.is(x, -0) ? '-0' : String(x)).join(' | '));
const bad = f => { try { f(); return 'no error' } catch (e) { return e.name + ': ' + e.message } };
const values = [0, 1, -1, 1.5, 2.5, -1.5, 127, 128, 255, 256, 65535, 65536, 2147483647, 2147483648, 4294967295, 4294967296, 1e20, -1e20, NaN, Infinity, -Infinity, 0.1, '7', null, undefined, true];
for (const C of [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array]) {
  show(C.name, C.BYTES_PER_ELEMENT, new C(2).BYTES_PER_ELEMENT, new C(values));
  const a = new C(4); for (let i = 0; i < 6; i++) a[i] = i * 50.5 - 10; show(a, a[4], a[-1], a.length);
}
const b = new ArrayBuffer(16), u = new Uint8Array(b), w = new Uint32Array(b, 4, 2), f = new Float64Array(b);
w[0] = 0x01020304; w[1] = 0xfffefdfc; show(u, f[0] === f[0], w.byteOffset, w.byteLength, w.buffer === b, u.buffer === w.buffer);
f[1] = Math.PI; show(u); show(new Float32Array(b, 8), b.byteLength, ArrayBuffer.isView(w), ArrayBuffer.isView(b));
u.set([1, 2, 3], 13); show(u.subarray(-4), u.subarray(2, 5), u.slice(-3), u.slice(4, 2)); u.subarray(0, 4).fill(9); show(u);
u.set(u.subarray(0, 8), 2); show(u); u.copyWithin(0, 8); show(u);
new Int16Array(b).set(new Int8Array([-1, -2, -3])); show(u); show(b.slice(2, 6).byteLength, new Uint8Array(b.slice(2, 6)));
const s = new Float64Array([3, -1, NaN, 0, -0, 10, 2]); show(s.sort()); show(s.sort((a, b) => b - a), s.indexOf(10), s.includes(NaN), s.lastIndexOf(99));
show(u.map(x => x * 2), u.filter(x => x > 200), u.reduce((a, b) => a + b), u.some(x => x === 255), u.every(x => x < 256), u.find(x => x > 20), u.findIndex(x => x > 20), u.reverse(), u.join('-'), String(new Int8Array([1, 2])));
let sum = 0; for (const x of u) sum += x; u.forEach((x, i) => sum += x * i); show(sum, [...new Uint16Array([5, 6])].length, Math.max(...new Int8Array([4, 9, -3])));
for (const k in new Int8Array(2)) show(k, typeof k); show(Object.keys(new Int8Array(3)).join(), 1 in new Int8Array(2), 2 in new Int8Array(2), Array.isArray(u), u instanceof Uint8Array, u instanceof Array, typeof u);
show(Uint8Array.from([1, 2, 3], x => x * 2), Int16Array.of(7, 8), new Uint8Array(new Set([1, 2])), new Uint8Array({ length: 2, 0: 5 }), new Float32Array(new Uint8Array([1, 2])), new Uint8Array('3'), new Uint8Array());
show(bad(() => new Uint8Array(-1)), bad(() => new Uint32Array(b, 1)), bad(() => new Uint32Array(new ArrayBuffer(5))), bad(() => new Uint8Array(b, 20)), bad(() => new Uint8Array(b, 8, 20)), bad(() => u.set([1], 16)), bad(() => new DataView(b, 17)), bad(() => new DataView(b).getInt32(13)));
const d = new DataView(b, 2, 12); show(d.byteLength, d.byteOffset, d.buffer === b);
d.setInt16(0, -2); d.setUint16(2, 65534, true); d.setFloat32(4, 1.5); d.setUint32(8, 0xdeadbeef, true); show(u, d.getInt16(0), d.getInt16(0, true), d.getUint16(2, true), d.getFloat32(4), d.getUint32(8), d.getInt32(8, true), d.getInt8(8), d.getUint8(8));
d.setFloat64(1, -0.1, true); show(d.getFloat64(1, true), d.getFloat64(1)); d.setInt8(0, 200); d.setUint8(1, -1); show(d.getUint8(0), d.getInt8(1));
class Bytes extends Uint8Array { total() { let t = 0; for (let i = 0; i < this.length; i++) t += this[i]; return t } } show(new Bytes([1, 2, 3]).total(), new Bytes(5).fill(3).subarray(1).total());
const many = []; for (let i = 0; i < 3000; i++) { const a = new Int32Array(100); a[5] = i; if (i % 100 === 0) many.push(a) } show(many.reduce((t, a) => t + a[5] + a.length, 0));
const big = new Float64Array(200000); for (let i = 0; i < big.length; i++) big[i] = i / 2; for (let i = 0; i < 20000; i++) many.push({ i }); let t = 0; for (let i = 0; i < big.length; i++) t += big[i]; show(t);
const o = { a: new Uint8Array(3), '5': 1 }; o.a[o.a.length - 1] = o['5']; o.a.name = 'x'; show(o.a, o.a.name, o.a['2'], o.a['length']);
