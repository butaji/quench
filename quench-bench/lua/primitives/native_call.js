const N = Number(process.argv[2] || 0);
let s = 0; const t = {};
for (let i = 1; i <= N; i++) { if (Object.is(t, t)) s = s + 1; }
console.log(s);
