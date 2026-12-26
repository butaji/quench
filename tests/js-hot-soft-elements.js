// Compiled code learns that x[i] gives fractions; whole numbers, holes, texts, objects, missing places and typed arrays met later must still read right.
function mix(x, y, n) { let s = 0.5; for (let i = 0; i < n; i++) s = s + x[i] * y[i]; return s; }
function axpy(x, y, a, n) { for (let i = 0; i < n; i++) y[i] = a * x[i] + y[i]; return y; }
function pick(x, i) { return x[i]; }
function heat(x) { let s = 0.25; for (let i = 0; i < 40; i++) s += pick(x, i & 7) - 0.125; return s; }
const f = [0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5], g = [1.25, 2.25, 3.25, 4.25, 5.25, 6.25, 7.25, 8.25];
let t = 0;
const until = Date.now() + 700;
while (Date.now() < until) { for (let k = 0; k < 200; k++) { t = mix(f, g, 8) + heat(f); axpy(f, g.slice(), 0.5, 8); } }
const out = [t];
out.push(mix([1, 2, 3], [4, 5, 6], 3), mix([1.5, 2, -0], [2, 0.5, 7], 3));
out.push(mix([1.5, , 3], [2, 2, 2], 3), mix([1.5], [2], 2), mix(["2", null, true], [1.5, 2.5, 3.5], 3));
out.push(mix(new Float64Array(f), new Int32Array([1, 2, 3, 4, 5, 6, 7, 8]), 8));
out.push(mix([{ valueOf() { return 2.5; } }], [2], 1), String(mix(["a"], [2], 1)));
out.push(JSON.stringify(axpy([1, 2, 3], [1, 2, 3], 2, 3)), JSON.stringify(axpy([0.5, 1], [0.5, 1], 2, 2)));
out.push(JSON.stringify([pick([1, 2], 0), pick([1, 2], 5) === undefined, pick("abc", 1), pick({ 3: 4 }, 3), pick(f, "2"), pick([, 1], 0) === undefined]));
out.push(Object.is(pick([-0], 0), -0), Object.is(pick([0], 0), 0), typeof pick([7], 0), String(pick([7], 0)), pick([7], 0) === 7, [7].includes(pick([7], 0)));
out.push(new Map([[7, "seven"]]).get(pick([7], 0)), ["a", "b", "c"][pick([2], 0)], { 2: "two" }[pick([2], 0)], JSON.stringify(pick([3], 0)), 1 << pick([3], 0));
Array.prototype[1] = 9; out.push(pick([1.5, , 2.5], 1)); delete Array.prototype[1];
try { pick(null, 0); } catch (e) { out.push(e instanceof TypeError); }
const want = "349.75|32.5|4.5|NaN|NaN|7|186.5|5.5|NaN|[3,6,9]|[1.5,3]|[1,true,\"b\",4,2.5,true]|true|true|number|7|true|true|seven|c|two|3|8|9|true";
const got = out.join("|");
if (got !== want) throw new Error(got);
console.log("js-hot-soft-elements ok");
