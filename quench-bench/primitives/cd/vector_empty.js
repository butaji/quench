function Vector() {
    this.storage = undefined;
    this.first_idx = 1;
    this.last_idx = 1;
}
Vector.prototype.first_idx = 79;
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const v = new Vector();
    if (v.storage === undefined) total += 1;
}
console.log(total);
