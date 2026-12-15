const n = Number(process.argv[2] || 0);
function filled() {
    const flags = new Array(1024);
    for (let i = 0; i < 1024; i++) flags[i] = true;
    return flags;
}
let count = 0;
for (let base = 0; base < n; base += 1024) {
    const flags = filled();
    const size = Math.min(1024, n - base);
    if (flags[0] && flags[size - 1] && flags[1023]) count += size;
}
console.log(count);
