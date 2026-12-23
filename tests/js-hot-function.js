// A function that keeps running is compiled while it runs: it gets much faster and the answers stay the same.
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
const table = [1, {
  add(a, b) { return a + b + this.base; },
  base: 10,
}];
const twice = (f) => (x) => f(f(x));
function same(got, want) { if (got !== want) throw new Error("got " + got + ", want " + want); }
function round() {
  const start = Date.now();
  same(fib(26), 121393);
  return Date.now() - start;
}
const first = Math.max(round(), round());
let rounds = 0;
while (round() * 3 > first) if (++rounds === 400) throw new Error("nothing was compiled");
for (let r = 0; r < 20; r++) {
  let sum = 0;
  for (let i = 0; i < 20000; i++) sum = table[1].add(sum, twice((x) => x + 1)(i)) % 1000003;
  same(sum, 229400);
}
function literal(i) { return [i, null, , 3]; }
for (let i = 0; i < 300000; i++) { const a = literal(i); if (a[1] !== null || 2 in a) throw new Error("null or a hole in a hot literal was copied at " + i); }
print("js hot function ok");
