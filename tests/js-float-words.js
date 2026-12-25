// A float that is a whole number of up to 48 bits is kept as an integer; every other float stays as it is.
const buf = new ArrayBuffer(8), f64 = new Float64Array(buf), f32 = new Float32Array(buf), u32 = new Uint32Array(buf);
const show = (v) => (Object.is(v, -0) ? "-0" : String(v));
const edge = [0, -0, 1, -1, 0.5, -0.5, 2 ** 31, -(2 ** 31), 2 ** 47 - 1, 2 ** 47, -(2 ** 47), -(2 ** 47) - 1, 2 ** 48, 2 ** 53 - 1, 2 ** 53, 2 ** 53 + 2,
  2 ** 62, 2 ** 63, -(2 ** 63), 2 ** 64, 1e300, -1e300, Infinity, -Infinity, NaN, 5e-324, -5e-324, 1.7976931348623157e308];
for (const x of edge) {
  f64[0] = x;
  const a = f64[0];
  f32[0] = x;
  const b = f32[0];
  console.log(show(x), show(a), show(b), show(x + 0), show(x * 1), show(x * -1), show(x - 0), show(x / 1), show(-x), show(Math.fround(x)), a === x || a !== a, new Map([[x, "met"]]).get(a));
}
for (const [lo, hi] of [[0, 0x7ff80000], [1, 0x7ff00000], [0, 0xfff80000], [0xffffffff, 0xffffffff], [0, 0x80000000], [0, 0x42e00000], [0, 0xc3e00000], [0, 0x43e00000]]) {
  u32[0] = lo; u32[1] = hi;
  console.log(show(f64[0]), typeof f64[0], show(f64[0] + 1));
}
let h = 0;
for (let i = 0, x = 1; i < 2000; i++) { x = (x * 1103515245 + 12345) % 2147483648; f64[0] = (x - 1073741824) * 2 ** ((i % 90) - 30); h = (h * 31 + (f64[0] % 1000003)) % 1000003; }
console.log(h.toFixed(6), parseFloat("140737488355328"), parseInt("140737488355329"), 140737488355327 + 1, -140737488355328 - 1);
