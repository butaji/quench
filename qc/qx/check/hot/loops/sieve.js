function round(K) {
  const f = [];
  for (let i = 0; i <= K; i++) f[i] = true;
  let c = 0;
  for (let i = 2; i <= K; i++) if (f[i]) { c++; for (let j = i + i; j <= K; j += i) f[j] = false; }
  return c;
}
let r = 0;
for (let q = 0; q < 60000; q++) r = round(4000);
console.log(r === 550 ? "ok" : r);
