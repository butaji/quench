// Compiled reads and writes of typed arrays see a buffer that was taken away or changed its size, another kind of array, and every index and value.
const K = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array];
const vals = [0, 1, -1, 127, 128, 255, 256, 300, 32768, 65535, 65536, 2147483647, 2147483648, 4294967295, 4294967296, -2147483649, 0.5, 1.5, 2.5, -0.5, -0, NaN, Infinity, 1e300, 9007199254740991, "7", null, undefined, true];
const keys = [0, 3, 7, 8, -1, 1.5, "2", "x"];
function maker() { return Function("a", "k", "x", "let s = 0; for (let i = 0; i < 4; i++) { a[k] = x; s = a[k]; } return s;"); }
function warm(f, a) { for (let i = 0; i < 30000; i++) f(a, i & 7, i & 63); }
let sum = 0;
const mix = (v) => { const t = typeof v + String(v) + (Object.is(v, -0) ? "-" : ""); for (let i = 0; i < t.length; i++) sum = (sum * 31 + t.charCodeAt(i)) | 0; };
for (const T of K) {
  const f = maker(), a = new T(8), b = new T(new ArrayBuffer(96), 16, 8);
  warm(f, a); warm(f, b);
  for (const k of keys) for (const x of vals) { mix(f(a, k, x)); mix(f(b, k, x)); }
  for (let i = 0; i < 8; i++) { mix(a[i]); mix(b[i]); }
  mix(Object.keys(a).join());
  for (const U of K) { const o = new U(8); mix(f(o, 2, 200)); mix(f(o, 9, 200)); }
  mix(f([1, 2, 3], 1, 5)); mix(f({}, 1, 5)); mix(f("abc", 1, 5));
  const own = new ArrayBuffer(64), v = new T(own, 0, 4); f(v, 1, 9);
  const next = own.transfer(); mix(f(v, 1, 4)); mix(v.length); mix(new T(next)[1]);
  const wide = new ArrayBuffer(32, { maxByteLength: 64 }), all = new T(wide), some = new T(wide, 8, 2);
  f(all, 1, 3); f(some, 1, 6); mix(f(all, 32 / T.BYTES_PER_ELEMENT, 1));
  wide.resize(64); mix(f(all, 32 / T.BYTES_PER_ELEMENT, 1)); mix(all.length); wide.resize(8); mix(f(some, 1, 6)); mix(some.length); mix(f(all, 0, 2));
  wide.resize(32); mix(f(some, 1, 6)); mix(some[0]);
  console.log(T.name, sum);
}
const g = Function("h", "n", "let t = 0; for (let i = 0; i < n; i++) { h[i & 15] = i; t = (t + h[(i + 5) & 15]) | 0; if (i === n - 9) cut(); } return t;");
globalThis.cut = () => 0; const h = new Int32Array(16); g(h, 50000);
globalThis.cut = () => 0; console.log(g(h, 50000)); globalThis.cut = () => { h.buffer.transfer(); return 0; }; console.log(g(h, 50000), h.length, h[0]);
