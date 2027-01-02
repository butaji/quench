// What is no number is asked for the one it stands for, also in code that has met only numbers until then.
function up(x) { let y = x; y++; return y; }
function minus(x) { return -x; }
function plus(x) { return +x; }
function bits(a, b) { return (a + b) | 0; }
function three(a, b, c) { return (a + b + c) >> 1; }
const say = [], box = { valueOf() { return 41; } }, text = { toString() { return "7"; } };
const odd = [undefined, null, true, false, "12", " 5 ", "x", "", box, text, 1.5, -0, 2 ** 40, 2 ** 53, NaN, Infinity, [3], new Date(5), 0x7fffffff];
for (let round = 0; round < 3; round++) {
  let n = 0;
  for (let i = 0; i < 20000; i++) n = (n + up(i) + minus(i) + plus(i) + bits(i, n) + three(i, n, 1)) & 0xffffff;
  say.push(n);
  for (const x of odd) say.push([up(x), minus(x), plus(x), bits(x, 1), bits(1, x), bits(x, x), three(x, 2, 3), three(1, x, 3), three(1, 2, x)].join());
}
for (const f of [() => up(1n), () => plus(1n), () => bits(1n, 2), () => plus(Symbol("a")), () => up({ valueOf() { throw new Error("asked"); } })]) try { say.push(String(f())); } catch (e) { say.push(e.name); }
console.log(say.join("\n"));
