// Sums as element keys, and sums cut to 32 bits, mean the same in compiled code for every kind of operand.
const a = [], t = new Int32Array(64), o = { "a1": "x", "3": "three", "-1": "neg" };
for (let i = 0; i < 64; i++) { a.push(i * 2); t[i] = i * 3; }
function read(v, i, j) { return v[i + j]; }
function less(v, i) { return v[i - 1]; }
function write(v, i, x) { v[i + 1] = x; v[i - 1] += x; return v[i + 1]; }
function cut(x, y) { return (x + y) | 0; }
function down(x, y) { return (x - y) >> 1; }
function up(x, y) { return 7 & (x + y); }
let s = 0;
for (let k = 0; k < 200000; k++) { const i = k & 31; s = (s + read(a, i, 3) + read(t, i, 5) + less(t, i + 1) + write(t, 40, k & 7) + cut(k, s) + down(s, k) + up(k, i)) | 0; }
console.log(s, t.slice(38, 42).join());
const show = f => { try { return String(f()); } catch (e) { return e.constructor.name; } };
const odd = [[a, 1.5, 1.5], [a, 0.5, 1], [a, 64, 1], [a, -2, 1], [t, 2.5, 0.5], [t, 64, 0], [o, "a", 1], [o, 1, 2], [o, -2, 1], ["text", 1, 1], [a, 1n, 2n], [a, 1n, 1], [a, 140737488355327, 1], [a, null, 1], [a, undefined, 1], [a, "leng", "th"], [null, 1, 1], [a, { valueOf: () => 4 }, 1], [a, Symbol.iterator, 1]];
for (const [v, i, j] of odd) console.log(show(() => read(v, i, j)), show(() => less(v, i)));
const nums = [[2147483647, 1], [4294967295, 4294967295], [140737488355327, 140737488355327], [-140737488355328, -5], [1e300, 1], [0.7, 0.6], [-0.7, -0.6], [NaN, 1], [Infinity, 1], [1.5, 2], ["5", 1], [5, "1"], [null, 3], [undefined, 3], [2n, 3n], [{ valueOf: () => 9 }, 1], [9007199254740991, 1], [-2147483648, -1]];
for (const [x, y] of nums) console.log(show(() => cut(x, y)), show(() => down(x, y)), show(() => up(x, y)));
console.log(show(() => write([1, 2, 3], 1.5, 4)), show(() => write({}, "k", 4)), show(() => write(Object.freeze([1, 2]), 0, 4)));
