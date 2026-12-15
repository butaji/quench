const n = Number(process.argv[2] || 0);
const flags = [];
const width = 1024;
for (let i = 1; i <= width; i++) flags.push(i % 3 !== 0);
let count = 0;
for (let base = 0; base < n; base += width) {
    const size = Math.min(width, n - base);
    for (let i = 1; i <= size; i++) {
        if (flags[i - 1]) count++;
    }
}
console.log(count);
