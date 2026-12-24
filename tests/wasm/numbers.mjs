// Writes numbers.wasm: one function for each number instruction, run on every pair of edge values, folded into one number an instruction.
// node tests/wasm/numbers.mjs writes the module and, from Node's own run of it, numbers.expected.
import { writeFileSync } from 'node:fs';
const signed = (n) => { const out = []; for (n = BigInt(n); ;) { const b = Number(n & 127n); n >>= 7n; if ((n === 0n && !(b & 64)) || (n === -1n && (b & 64))) return [...out, b]; out.push(b | 128); } };
const count = (n) => { const out = []; do { const b = n & 127; n >>>= 7; out.push(n ? b | 128 : b); } while (n); return out; };
const vec = (xs) => [...count(xs.length), ...xs.flat()];
const section = (id, bytes) => [id, ...count(bytes.length), ...bytes];
const bytesOf = (Kind, xs) => [...new Uint8Array(new Kind(xs).buffer)];
const small = [2147483647.5, -2147483648.5, 0, -0, 0.5, -0.9, 1.5, 2.5, 3.5, 1e5, 4194304.75, 7];
const tables = {
  i: [4, Int32Array, [0, -1, 1, 2, -2, 7, 31, 32, 33, 255, -128, 65535, 32768, 2147483647, -2147483648, 1234567, -987654321], [0x28, 2]],
  l: [8, BigInt64Array, [0n, -1n, 1n, 2n, -2n, 63n, 64n, 65n, 255n, 4294967296n, -4294967297n, 9223372036854775807n, -9223372036854775808n, 1234567890123456789n, -987654321987654321n, 140737488355328n, 9007199254740993n, 36028797018963969n], [0x29, 3]],
  f: [4, Float32Array, [...small, -1, 1e10, -1e10, 3.4e38, 1e-45, 1e-38, 0.1, Infinity, -Infinity, NaN], [0x2a, 2]],
  d: [8, Float64Array, [...small, -1, 1e10, -1e10, 0.1, 1e300, 5e-324, 9.3e18, 1.8e19, 4503599627370497.5, 16777217, 1.0000000596046448, Infinity, -Infinity, NaN], [0x2b, 3]],
};
const ops = [];
const row = (from, to, shape) => { for (let op = from; op <= to; op++) ops.push([[op], shape]); };
for (const [from, to, shape] of [[0x45, 0x45, 'i:i'], [0x46, 0x4f, 'ii:i'], [0x50, 0x50, 'l:i'], [0x51, 0x5a, 'll:i'], [0x5b, 0x60, 'ff:i'], [0x61, 0x66, 'dd:i'], [0x67, 0x69, 'i:i'], [0x6a, 0x78, 'ii:i'],
  [0x79, 0x7b, 'l:l'], [0x7c, 0x8a, 'll:l'], [0x8b, 0x91, 'f:f'], [0x92, 0x98, 'ff:f'], [0x99, 0x9f, 'd:d'], [0xa0, 0xa6, 'dd:d'], [0xa7, 0xa7, 'l:i'], [0xa8, 0xa9, 'f:i'], [0xaa, 0xab, 'd:i'], [0xac, 0xad, 'i:l'],
  [0xae, 0xaf, 'f:l'], [0xb0, 0xb1, 'd:l'], [0xb2, 0xb3, 'i:f'], [0xb4, 0xb5, 'l:f'], [0xb6, 0xb6, 'd:f'], [0xb7, 0xb8, 'i:d'], [0xb9, 0xba, 'l:d'], [0xbb, 0xbb, 'f:d'], [0xbc, 0xbc, 'f:i'], [0xbd, 0xbd, 'd:l'],
  [0xbe, 0xbe, 'i:f'], [0xbf, 0xbf, 'l:d'], [0xc0, 0xc1, 'i:i'], [0xc2, 0xc4, 'l:l']]) row(from, to, shape);
['f:i', 'f:i', 'd:i', 'd:i', 'f:l', 'f:l', 'd:l', 'd:l'].forEach((shape, i) => ops.push([[0xfc, i], shape]));
const divides = ([op]) => (op >= 0x6d && op <= 0x70) || (op >= 0x7f && op <= 0x82), truncates = ([op]) => (op >= 0xa8 && op <= 0xab) || (op >= 0xae && op <= 0xb1);
const memory = [], place = {};
for (const k in tables) { while (memory.length % 8) memory.push(0); place[k] = memory.length; memory.push(...bytesOf(tables[k][1], tables[k][2])); }
const get = (i) => [0x20, ...count(i)], set = (i) => [0x21, ...count(i)], tee = (i) => [0x22, ...count(i)], int = (n) => [0x41, ...signed(n)];
// Locals: 0 and 1 the two places, 2 the fold, 3 a float result.
const each = (at, k, from, to, body) => { const [size] = tables[k]; return [...int(place[k] + from * size), ...set(at), 0x03, 0x40, ...body, ...get(at), ...int(size), 0x6a, ...tee(at), ...int(place[k] + to * size), 0x49, 0x0d, 0, 0x0b]; };
const load = (k, at) => [...get(at), ...tables[k][3], 0];
const folded = { i: [0xac], l: [], f: [0xbb], d: [] };
const whole = [...tee(3), ...get(3), 0x62, 0x04, 0x7e, 0x42, 0x7f, 0x05, ...get(3), 0xbd, 0x0b];
const run = ([op, shape]) => {
  const [args, result] = shape.split(':'), [a, b] = args, last = (k) => tables[k][2].length;
  const once = [...load(a, 0), ...(b ? load(b, 1) : []), ...op, ...folded[result], ...('fd'.includes(result) ? whole : []), ...get(2), 0x42, ...signed(1099511628211n), 0x7e, 0x85, ...set(2)];
  const inner = b ? each(1, b, divides(op) ? 2 : 0, last(b), once) : once;
  return [2, 2, 0x7f, 1, 0x7e, ...each(0, a, truncates(op) ? 2 : 0, truncates(op) ? small.length : last(a), inner), ...get(2), 0x0b];
};
const bodies = ops.map((op) => { const code = run(op); return [3, 2, 0x7f, 1, 0x7e, 1, 0x7c, ...code.slice(5)]; });
const main = [0, ...ops.flatMap((_, i) => [0x10, ...count(i)]), 0x0b];
const sized = (b) => [...count(b.length), ...b], name = (s) => sized([...Buffer.from(s)]);
const module = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0,
  ...section(1, vec([[0x60, 0, 1, 0x7e], [0x60, 0, ...vec(ops.map(() => [0x7e]))]])),
  ...section(3, vec([...ops.map(() => [0]), [1]])),
  ...section(5, vec([[0, 1]])),
  ...section(7, vec([[...name('main'), 0, ...count(ops.length)]])),
  ...section(10, vec([...bodies, main].map(sized))),
  ...section(11, vec([[0, ...int(0), 0x0b, ...sized(memory)]]))]);
const here = new URL('.', import.meta.url);
writeFileSync(new URL('numbers.wasm', here), module);
const { exports } = await WebAssembly.instantiate(await WebAssembly.compile(module));
writeFileSync(new URL('numbers.expected', here), exports.main().join('\n') + '\n');
