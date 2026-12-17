const n = process.argv[2] ? 5 : 3;
let a = {n: n};
for (let i = 1; i <= n; i++) a[i] = i;
let b = {n: 2 * a.n};
for (let i = 1; i <= a.n; i++) b[i] = a[i];
a = b;
console.log(a[n]);
