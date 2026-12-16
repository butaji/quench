function allocArray(n) {
    return {n};
}
function Vector() {
    this.storage = undefined;
    this.first_idx = 1;
    this.last_idx = 1;
}
Vector.prototype.init = function() {
    if (this.storage === undefined) this.storage = allocArray(10);
    this.storage[1] = 7;
    this.last_idx = this.last_idx + 1;
};
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const v = new Vector();
    v.init();
    total += v.last_idx;
}
console.log(total);
