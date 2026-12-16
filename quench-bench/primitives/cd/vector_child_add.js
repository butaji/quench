function base() {return 5;}
function create() {return base() + 2;}
function Vector() {
    this.storage = undefined;
    this.first_idx = 1;
    this.last_idx = 1;
}
Vector.prototype.init = function() {
    if (this.storage === undefined) this.storage = {n: 10}; else {
        let j = 0;
        while (j < 1) j = j + 1;
        return;
    }
    this.storage[this.last_idx] = create();
    this.last_idx = this.last_idx + 1;
};
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
let total = 0;
for (let i = 1; i <= n; ++i) {
    const v = new Vector();
    v.init();
    total += (v.last_idx + v.storage[1]);
}
console.log(total);
