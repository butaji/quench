function probe() { return false; }
function allocArray(n) { return {n}; }
if (probe()) {
    const make = undefined;
    allocArray = function(n) {
        const t = make(n, 1);
        t.n = n;
        return t;
    };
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
const v = new Vector();
v.init();
console.log(v.first_idx + n);
