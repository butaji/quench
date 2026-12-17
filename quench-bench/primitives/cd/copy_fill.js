const n = process.argv[2] ? 5 : 3;
const a = {n: 10};
const b = {n: 10};
for (let i = 1; i <= n; i++) a[i] = i;
for (let i = 1; i <= n; i++) b[i] = a[i];
console.log(b[1]);
