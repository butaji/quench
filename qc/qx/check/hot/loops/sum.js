function round(K) { let s = 0; for (let i = 1; i <= K; i++) s += i; return s; }
let r = 0;
for (let q = 0; q < 1000000; q++) r = round(10000);
console.log(r === 50005000 ? "ok" : r);
