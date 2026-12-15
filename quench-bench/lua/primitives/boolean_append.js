const n = Number(process.argv[2] || 0);
const flags = [];
for (let i = 0; i < n; i++) flags[i] = true;
console.log(flags.length);
