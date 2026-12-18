// JetStream lazy-collections' step: a generator resumed once per value by for-of.
const N = Number(process.argv[2] || 0);
function* range(n) {
  for (let i = 0; i < n; i++) yield i;
}
let total = 0;
for (const v of range(N)) total = total + v;
console.log(total);
