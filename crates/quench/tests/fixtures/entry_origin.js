function read(a, b, n) {
    let total = 0;
    for (let i = 0; i < n; i++) {
        total = total + a[0] + b[1];
    }
    return total;
}
const a = [], b = [];
for (let i = 0; i < 100; i++) {
    a[i] = i + 1;
    b[i] = 2 * (i + 1);
}
console.log(read(a, b, 100000));
