const log = [];
function attempt(f) {
  try { return f(); } catch ({ name, message }) { return name; } finally { log.push("done"); }
}
console.log(attempt(() => null.x), attempt(() => 5), log.length);
const { a, ...rest } = { a: 1, b: [2, 3], c: "x" };
const [p, , q = 7, ...tail] = [1, 2, undefined, 4, 5];
console.log(a, JSON.stringify(rest), p, q, tail.length);
let sum = 44;
console.log(eval("sum + 1"), new Function("x", "return x * 2")(21));
