// Writes order.wasm: random functions that mix reads and effects on the value stack, since a read must see every effect before it and none after it.
// node tests/wasm/order.mjs [SEED] writes the module (seed 35 catches a read moved before a waiting call) and, from Node's own run of it, order.expected.
import { writeFileSync } from 'node:fs';
let seed = +(process.argv[2] ?? 35); const R = (n) => (seed = Math.imul(seed, 1103515245) + 12345 >>> 0, (seed >>> 8) % n), of = (xs) => xs[R(xs.length)];
const signed = (n) => { const out = []; for (;;) { const b = n & 127; n >>= 7; if ((n === 0 && !(b & 64)) || (n === -1 && (b & 64))) return [...out, b]; out.push(b | 128); } };
const count = (n) => { const out = []; do { const b = n & 127; n >>>= 7; out.push(n ? b | 128 : b); } while (n); return out; };
const vec = (xs) => [...count(xs.length), ...xs.flat()], sized = (b) => [...count(b.length), ...b], section = (id, bytes) => [id, ...sized(bytes)], name = (s) => sized([...Buffer.from(s)]);
const int = (n) => [0x41, ...signed(n)], get = (i) => [0x20, i], set = (i) => [0x21, i], tee = (i) => [0x22, i], read = (i) => [0x23, i], write = (i) => [0x24, i], call = (f) => [0x10, ...count(f)], load = (op, at) => [...int(at), op, 0, 0], store = (op, at, x) => [...int(at), ...x, op, 0, 0];
const PLACES = [8, 12, 16, 20], [ADD, SUB, AND, XOR, LESS] = [0x6a, 0x6b, 0x71, 0x73, 0x48].map((x) => [x]);
// Helpers 0 to 3 take one value, 4 takes two, 5 takes and gives two; each changes and reads memory or a global.
const helpers = [
  [0, [...store(0x36, 8, [...load(0x28, 8), ...get(0), ...ADD]), ...int(3)]], [0, [...read(0), ...get(0), ...ADD, ...write(0), ...load(0x28, 12)]], [0, [...store(0x3a, 13, get(0)), ...read(1)]],
  [0, [...get(0), ...write(1), ...store(0x36, 16, read(0)), ...load(0x2c, 13)]], [1, [...store(0x36, 20, [...get(0), ...get(1), ...SUB]), ...load(0x28, 16)]], [2, [...store(0x36, 12, get(1)), ...load(0x28, 8), ...get(0)]]];
/** Random code that leaves one value; blocks nest DEPTH deep. [least values it needs, how many more it leaves, its code] */
const code = (depth) => {
  const out = []; let n = 0;
  for (let i = 4 + R(13); i > 0; i--) {
    const [needs, more, make] = of([
      [0, 1, () => int(R(300) - 3)], [0, 1, () => get(R(5))], [0, 1, () => load(of([0x28, 0x2c, 0x2d, 0x2e]), of(PLACES))], [0, 1, () => read(R(2))], [1, 0, () => call(R(4))], [2, -1, () => of([ADD, SUB, AND, XOR, LESS, call(4)])],
      [1, 0, () => tee(R(5))], [1, -1, () => set(R(5))], [1, -1, () => write(R(2))], [1, -1, () => [...set(5), ...store(of([0x36, 0x3a]), of(PLACES), get(5))]], [2, 0, () => call(5)], [3, -2, () => [0x1b]], [1, -1, () => [0x1a]],
      ...(depth ? [[1, 0, () => [0x04, 0x7f, ...code(depth - 1), 0x05, ...code(depth - 1), 0x0b]], [0, 1, () => [0x02, 0x7f, ...code(depth - 1), ...get(R(5)), 0x0d, 0, ...of([call(1), tee(2), [0x45]]), 0x0b]]] : [])]);
    if (n >= needs && n + more < 6) { out.push(...make()); n += more; }
  }
  if (!n) { out.push(...get(R(5))); n = 1; }
  for (; n > 1; n--) out.push(...of([ADD, XOR, call(4)]));
  return out;
};
const GROUPS = 8, EACH = 3, bodies = Array.from({ length: GROUPS * EACH }, () => [1, 4, 0x7f, ...code(2), 0x0b]);
// Local 0 folds what each function of a group returns and leaves in the places and globals, from the same start.
const fold = (x) => [...get(0), ...x, 0xad, 0x85, 0x42, ...signed(16777619), 0x7e, ...set(0)];
const group = (g) => [1, 1, 0x7e, ...Array.from({ length: EACH }, (_, i) => [...int(1), ...write(0), ...int(2), ...write(1), ...PLACES.flatMap((p) => store(0x36, p, int(p * 0x810381))),
  ...fold([...int(of([1, 0, 200])), ...int(of([2, -5, 77])), ...call(helpers.length + g * EACH + i)]), ...[...PLACES.map((p) => load(0x28, p)), read(0), read(1)].flatMap(fold)]).flat(), ...get(0), 0x0b];
const main = [0, ...Array.from({ length: GROUPS }, (_, g) => call(helpers.length + bodies.length + g)).flat(), 0x0b], I = 0x7f;
const module = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0,
  ...section(1, vec([[0x60, 1, I, 1, I], [0x60, 2, I, I, 1, I], [0x60, 2, I, I, 2, I, I], [0x60, 0, 1, 0x7e], [0x60, 0, ...vec(Array(GROUPS).fill([0x7e]))]])),
  ...section(3, vec([...helpers.map(([t]) => [t]), ...bodies.map(() => [1]), ...Array(GROUPS).fill([3]), [4]])),
  ...section(5, vec([[0, 1]])), ...section(6, vec([1, 2].map((n) => [I, 1, ...int(n), 0x0b]))),
  ...section(7, vec([[...name('main'), 0, ...count(helpers.length + bodies.length + GROUPS)]])),
  ...section(10, vec([...helpers.map(([, c]) => [0, ...c, 0x0b]), ...bodies, ...Array.from({ length: GROUPS }, (_, g) => group(g)), main].map(sized)))]);
const here = new URL('.', import.meta.url);
writeFileSync(new URL('order.wasm', here), module);
const { exports } = await WebAssembly.instantiate(await WebAssembly.compile(module));
writeFileSync(new URL('order.expected', here), exports.main().join('\n') + '\n');
