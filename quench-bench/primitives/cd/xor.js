const n = process.argv[2] ? (process.argv[3] ? 999998 : 2000000) : 0;
let total = 0;
for (let i = 1; i <= n; ++i) total ^= i;
console.log(total);
