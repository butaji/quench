const n = process.argv[2] ? 5 : 3;
const a = {n: 10};
const b = {n: 10};
a[n] = n;
b[n] = a[n];
console.log(b[n]);
