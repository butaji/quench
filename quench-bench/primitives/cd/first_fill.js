const n = process.argv[2] ? 5 : 3;
const b = {n: 10};
for (let i = 1; i <= n; i++) b[i] = i;
console.log(b[1]);
