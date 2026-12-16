const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const size = 10;
    const v = {storage: {n: size}, last_idx: 1};
    v.storage[v.last_idx] = 7;
    v.last_idx = v.last_idx + 1;
    total += (v.last_idx + v.storage[1]);
}
console.log(total);
