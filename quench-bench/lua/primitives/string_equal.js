const N = Number(process.argv[2] || 0);
const text = '{"key": [1, 2.5, "v"], "b": true}';
const len = text.length; let hits = 0;
for (let i = 1; i <= N; i++) {
  const c = text.charAt(i % len);
  if (c === '"' || c === ',' || c === '[') hits = hits + 1;
}
console.log(hits);
