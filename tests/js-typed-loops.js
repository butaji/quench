// A loop asks once what kind of typed array it has. Everything that can change under the loop must still show.
const out = [];
const say = (...a) => out.push(a.join(" "));
const N = 3000;
function fill(a, n) { for (let i = 0; i < n; i++) a[i & 63] = i; return a[3]; }
function sum(a, n) { let s = 0; for (let i = 0; i < n; i++) s = (s + a[(i + 1) & 63]) | 0; return s; }
function mean(a, n) { let s = 0.5; for (let i = 0; i < n; i++) s += a[i & 63] * 0.5; return s; }
function copy(a, b, n) { for (let i = 0; i < n; i++) b[i] = a[i]; return b[n - 1]; }
function shift(a, b, n) { for (let i = 0; i < n; i++) b[i] = a[i] + 1; return b[n - 1]; }
function past(a, n) { let u = 0; for (let i = 0; i < n; i++) if (a[i] === undefined) u++; return u; }
function calls(a, n, f) { let s = 0; for (let i = 0; i < n; i++) { if (i === n - 9) f(); s += a[i & 63] === undefined ? 1000 : a[i & 63]; } return s; }
function turns(as, n) { let a = as[0], s = 0; for (let i = 0; i < n; i++) { s += a[i & 7]; a = as[i % as.length]; } return s; }
function nested(a, w, h) { let s = 0; for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { a[y * w + x] = x ^ y; s += a[y * w + x]; } return s; }
const kinds = [Int32Array, Uint32Array, Float32Array, Float64Array, Uint8Array, Uint8ClampedArray, Int8Array, Int16Array, Uint16Array];
for (let r = 0; r < 60; r++) { fill(new Int32Array(64), N); sum(new Int32Array(64).fill(r), N); mean(new Float32Array(64).fill(r), N); copy(new Int32Array(N), new Int32Array(N), N); shift(new Int32Array(N), new Int32Array(N), N); past(new Int32Array(N), N); calls(new Int32Array(64), N, () => 0); turns([new Int32Array(8), new Int32Array(8)], N); nested(new Int32Array(1024), 32, 32); }
for (const K of kinds) {
  const a = new K(64); say(K.name, fill(a, N), sum(a, N), mean(a, N), [...a].slice(0, 5));
  const big = new K(N); for (let i = 0; i < N; i++) big[i] = i * 7.25 - 900;
  say(copy(big, new K(N), N), copy(big, new Int32Array(N), N), copy(big, new Float64Array(N), N), copy(big, new Array(N), N));
  say(past(big, N + 5), nested(new K(1024), 32, 32), turns([new K(8).fill(3), new Float64Array(8).fill(1.5), [1, 2, 3, 4, 5, 6, 7, 8]], N));
}
{ const b = new ArrayBuffer(4 * N + 4), x = new Int32Array(b, 0, N), y = new Int32Array(b, 4, N); say("one buffer", shift(x, y, N), x[5], y[N - 1], shift(y, x, N), x[5]); }
{ const b = new ArrayBuffer(256), x = new Int32Array(b); x.fill(2); say("detached inside", calls(x, N, () => structuredClone(b, { transfer: [b] })), x.length, sum(x, N), fill(x, N), past(x, 70)); }
{ const b = new ArrayBuffer(256, { maxByteLength: 512 }), x = new Int32Array(b); x.fill(2); say("shrunk inside", calls(x, N, () => b.resize(16)), x.length, sum(x, N), past(x, 70)); b.resize(512); say("grown", x.length, sum(x, N), fill(x, N), past(x, 200)); }
{ const x = new Int32Array(new ArrayBuffer(256, { maxByteLength: 512 }), 0, 64); x.fill(3); say("fixed length", calls(x, N, () => x.buffer.resize(200)), x.length, sum(x, N)); }
{ let n = 0; const x = new Int32Array(64), v = { valueOf() { n++; return 7; } }; for (let i = 0; i < 64; i++) x[i] = v; say("valueOf", n, sum(x, N)); }
{ const x = new Float32Array(64); for (let i = 0; i < 64; i++) x[i] = i ? 1 / i : NaN; say("fractions", mean(x.map((v) => v || 0), N), mean(x, N), x[0], fill(x, 2), 1 / new Float32Array([-0])[0]); }
{ const f = (a, n) => { for (let i = 0; i < n; i++) a[i] = late; }; for (let i = 0; i < 40; i++) try { f(new Int32Array(64), 64); } catch (e) { if (i === 39) say(e.name); } }
let late = 4;
{ const f = (a, n) => { for (let i = 0; i < n; i++) a[i] = late; return a[n - 1]; }; for (let i = 0; i < 400; i++) f(new Int32Array(64), 64); say(f(new Int32Array(64), 64), f(new Int32Array(10), 64), f([], 64), f(new Float64Array(64), 64)); }
console.log(out.join("\n"));
