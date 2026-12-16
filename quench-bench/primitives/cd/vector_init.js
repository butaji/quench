function allocArray(n) {
    return {n};
}
function Vector() {
    this.storage = undefined;
    this.first_idx = 1;
    this.last_idx = 1;
}
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const v = new Vector();
    if (v.storage === undefined) v.storage = allocArray(10);
    total += v.storage.n;
}
console.log(total);
