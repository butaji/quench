const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const storage = {n: 10};
    storage[1] = 7;
    total += storage[1];
}
console.log(total);
