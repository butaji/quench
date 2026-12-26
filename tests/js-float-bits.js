// script
// Typed arrays keep the bits of every number, and fractions become whole numbers as the standard says.
const f64 = new Float64Array(1), u64 = new BigUint64Array(f64.buffer), f32 = new Float32Array(1), u32 = new Uint32Array(f32.buffer);
const bits = b => { u64[0] = b; return f64[0]; };
for (const b of [0n, 1n, 0x8000000000000000n, 0x3ff0000000000000n, 0x7ff0000000000000n, 0xfff0000000000000n, 0x7ff8000000000000n, 0x7ff0000000000001n, 0xfff8000000000123n, 0xffffffffffffffffn, 0x7fefffffffffffffn, 0x000fffffffffffffn, 0xc05ec00000000000n]) {
  const x = bits(b); print(String(x), Number.isNaN(x), typeof x, x === x, String(1 / x), x + 1);
}
let h = 0;
for (let i = 0; i < 4000; i++) { u32[0] = (i * 1049599 * 1021) >>> 0; const x = f32[0]; h = (h * 31 + (x !== x ? 7 : u32[0] % 1000003)) | 0; f32[0] = x; if (x === x) h = (h ^ u32[0]) | 0; }
print(h);
const e = [0.5, -0.5, 1.999, -1.999, 2147483647.5, 2147483648, 4294967295.9, 4294967296, -2147483649.5, 1e10, -1e10, 4611686018427387904, -4611686018427387904, 4611686018427388928, 9.3e18, -9.3e18, 1e20, 1.5e300, -1.5e300, NaN, Infinity, -Infinity, 5e-324, -0];
for (const x of e) print(String(x), x | 0, x >>> 0, ~~x, x << 1, x >> 1, x ^ 5);
const i8 = new Int8Array(e), u8 = new Uint8Array(e), u8c = new Uint8ClampedArray(e), i16 = new Int16Array(e), i32 = new Int32Array(e), u32a = new Uint32Array(e);
print(i8.join()); print(u8.join()); print(u8c.join()); print(i16.join()); print(i32.join()); print(u32a.join());
let s = 0; for (let r = 0; r < 300; r++) for (let i = 0; i < 24; i++) { i32[i % 24] = e[i] * 1.5; s = (s + i32[i] + ((e[i] * 0.75) | 0)) | 0; } print(s);
function checkScale(x) {
  const expected = x * Number("1000");
  let product = x;
  product *= 1000;
  if (!Object.is(1000 * x, expected) || !Object.is(x * 1000, expected) || !Object.is(product, expected)) {
    throw Error("scale " + x);
  }
}
for (const v of [0, -0, 1, -1, 0.25, 2147483647, -2147483648, 2147483648, 2 ** 47, Infinity, NaN, "2", null]) checkScale(v);
function zeroProducts(x) {
  if (!Object.is(0 * x, -0) || !Object.is(x * 0, -0)) throw Error("lost negative zero");
}
zeroProducts(-1);
