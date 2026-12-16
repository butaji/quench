function allocArray(n) {
    return {n};
}
function Vector(size) {
    this.storage = size > 0 ? allocArray(size) : null;
    this.first_idx = 1;
    this.last_idx = 1;
}
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const a = new Vector(1);
    total += a.storage.n;
}
console.log(total);
