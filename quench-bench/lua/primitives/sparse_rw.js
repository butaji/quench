const N = Number(process.argv[2] || 0);
const t = new Map(); let s = 0;
for (let i = 1; i <= N; i++) t.set((i * 7919) % 100003, i);
for (let i = 1; i <= N; i++) s = (s + (t.get((i * 7919) % 100003) ?? 0)) % 65536;
console.log(s);
