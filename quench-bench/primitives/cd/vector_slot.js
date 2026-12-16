const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const size = 10;
    const v = {storage: {n: size}};
    v.storage[1] = 7;
    total += v.storage[1];
}
console.log(total);
