const CAPACITY = 1 << 14, VALUE_MOD = 100003, SUM_MOD = 1000000007;
const rounds = Number(scriptArgs[1]);
const ring = new Array(CAPACITY);
let sum = 0;
for (let i = 0; i < rounds; i++) {
  const at = i % CAPACITY, old = ring[at];
  const a = ((old ? old.a : i % VALUE_MOD) + i) % VALUE_MOD;
  const b = ((old ? old.b : 0) + a + 3) % VALUE_MOD;
  const c = ((old ? old.c : 0) + b + 7) % VALUE_MOD;
  const next = {a: a, b: b, c: c};
  sum = (sum * 17 + a + 3 * b + 5 * c) % SUM_MOD;
  ring[at] = next;
}
console.log(sum);
