function Vector() {
    const size = 10;
    this.storage = {n: size};
    this.first_idx = 1;
    this.last_idx = 1;
}
Vector.prototype.first_idx = 79;
Vector.prototype.push = function(x) {
    if (this.storage == null) return;
    if (this.last_idx > this.storage.n) return;
    this.storage[this.last_idx] = x;
    this.last_idx = this.last_idx + 1;
};
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const v = new Vector();
    v.push(7);
    total += (v.last_idx + v.storage[1]);
}
console.log(total);
