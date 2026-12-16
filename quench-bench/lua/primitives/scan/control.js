const n = Number(process.argv[2]);
const mode = process.argv[3];
const flags = [], width = 1024;
const short = mode === "short";
const divisor = mode === "all" ? width + 1 : 3;
for (let i = 0; i < width; i++) flags[i] = short || (i + 1) % divisor !== 0;
let count = 0;
for (let base = 0; base < n; base += width) {
    const size = Math.min(width, n - base);
    if (mode === "count") {
        for (let i = 0; i < size; i++) count = count + 1;
    } else {
        for (let i = 0; i < size; i++) {
            if (flags[i]) count = count + 1;
        }
    }
}
console.log(count);
