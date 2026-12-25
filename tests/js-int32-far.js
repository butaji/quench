// The low 32 bits of a float of any size, against BigInt.
const low = (x) => Number.isFinite(x) ? Number(BigInt.asIntN(32, BigInt(Math.trunc(x)))) : 0;
let seed = 7, wrong = 0, n = 0; const next = () => (seed = (Math.imul(seed, 1103515245) + 12345) | 0) >>> 0;
const v = new DataView(new ArrayBuffer(8));
const look = (x) => { n++; const w = low(x); if ((x | 0) !== w || (x >>> 0) !== w >>> 0 || ~~x !== w || (x ^ 5) !== (w ^ 5) || (x << 3) !== w << 3 || new Int32Array([x])[0] !== w || new Uint8Array([x])[0] !== (w & 255) || Math.imul(x, 3) !== Math.imul(w, 3)) if (wrong++ < 5) console.log("wrong", x, x | 0, w); };
for (let e = -3; e < 1024; e++) for (const m of [1, 1.5, 1 + 2 ** -52, 2 - 2 ** -52, 1.2345678901234567]) { look(m * 2 ** e); look(-m * 2 ** e); }
for (let i = 0; i < 20000; i++) { v.setUint32(0, next()); v.setUint32(4, next()); look(v.getFloat64(0)); look((next() / 3) * 2 ** (next() % 60)); }
for (const x of [0, -0, NaN, Infinity, -Infinity, 2 ** 31, 2 ** 32, 2 ** 62, -(2 ** 62), 2 ** 63, -(2 ** 63), 2 ** 64, 2 ** 83, 2 ** 84, 2 ** 85, Number.MAX_VALUE, Number.MIN_VALUE]) look(x);
console.log(n, wrong);
