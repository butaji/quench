const N = Number(process.argv[2] || 0);
const table = new Map();
for (let i = 0; i < 256; i++) table.set(`key${i}`, 0);
let sum = 0;
for (let i = 1; i <= N; i++) {
  const key = `key${i & 255}`;
  table.set(key, i);
  sum = (sum + table.get(key)) % 65536;
}
console.log(sum);
