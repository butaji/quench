function Vector() {
    this.storage = null;
    this.first_idx = 1;
    this.last_idx = 1;
}
Vector.prototype.first_idx = 79;
Vector.prototype.step = function() {
    this.last_idx = this.last_idx + 1;
};
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const v = new Vector();
    v.step();
    total += v.last_idx;
}
console.log(total);
