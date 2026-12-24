// Float32 elements: ordinary, tiny, huge and special numbers both ways, and their bits.
var f = new Float32Array(1), u = new Uint32Array(f.buffer), out = [];
[0, -0, 1, -1, 0.1, -0.1, 1.5, 16777217, 3.4028234663852886e38, 3.4028235677973366e38, -3.5e38, 1e39, Infinity, -Infinity, NaN,
  1.1754943508222875e-38, 1.1754942807573643e-38, 1.401298464324817e-45, 7e-46, 7.1e-46, -1e-40, 1e-50, 5e-324, 255, -7].forEach(function (x) {
  f[0] = x; out.push(u[0].toString(16) + ":" + (Object.is(f[0], -0) ? "-0" : f[0]) + ":" + (Object.is(Math.fround(x), f[0])));
});
[0, 1, 0x7fffff, 0x800000, 0x7f7fffff, 0x7f800000, 0x80000000, 0x80000001, 0xff7fffff, 0xff800000, 0xbf800000].forEach(function (b) {
  u[0] = b; out.push(String(f[0]));
});
u[0] = 0x7fc00001; out.push(String(f[0]));
var s = 0, g = new Float32Array(1000);
for (var i = 0; i < 1000; i++) g[i] = (i - 500) * 0.37;
for (i = 0; i < 1000; i++) s += g[i];
out.push(s); console.log(out.join(" "));
