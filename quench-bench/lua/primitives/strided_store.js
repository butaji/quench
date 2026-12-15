const n = Number(process.argv[2] || 0);
const width = 1024;
const flags = [];
for (let i = 0; i < width; i++) flags[i] = true;
for (let base = 0; base < n; base += width) {
    const size = Math.min(width, n - base);
    for (let step = 2; step <= 5; step++) {
        let k = step + step;
        while (k <= size) {
            flags[k - 2] = false;
            k += step;
        }
    }
}
let count = 0;
for (let i = 0; i < width; i++) {
    if (flags[i]) count++;
}
console.log(count);
