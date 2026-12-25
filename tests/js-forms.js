class Shape {
  #n;
  constructor(n) { this.#n = n; }
  get size() { return this.#n; }
  area() { return this.#n * this.#n; }
}
class Box extends Shape {
  area() { return super.area() + 0.5; }
}
function* upTo(n) { for (let i = 0; i < n; i++) yield i; }
function attempt(f) {
  try { return f(); } catch ({ name, message }) { return name; } finally { log.push("done"); }
}
const log = [];
const adders = [];
for (let i = 0; i < 3; i++) adders.push((x) => x + i);
let sum = 0;
outer: for (const x of upTo(10)) {
  switch (x % 4) { case 1: continue outer; case 3: if (x > 6) break outer; default: sum += x; }
}
const { a, ...rest } = { a: 1, b: [2, 3], c: "x" };
const [p, , q = 7, ...tail] = [1, 2, undefined, 4, 5];
console.log(sum, new Box(3).area(), new Box(4).size, adders.map((f) => f(10)).join());
console.log(attempt(() => null.x), attempt(() => 5), log.length, a, JSON.stringify(rest), p, q, tail.length);
console.log(`${"a-b-c".replace(/-(\w)/g, (_, c) => c.toUpperCase())} ${typeof rest?.d} ${2 ** 10 | 1} ${0.1 + 0.2}`);
Promise.resolve(3).then((v) => console.log("later", v));
(async () => { for await (const v of upTo(2)) console.log("async", v); })();
console.log(eval("sum + 1"), new Function("x", "return x * 2")(21));
