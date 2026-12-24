function sum(n) { let s = 0; for (let i = 0; i < n; i++) s += i; return s }
let all = 0;
for (let k = 0; k < 3000; k++) all += sum(1000);
print(all);
