function probe() { throw 'missing'; }
function allocArray(n) { return {n}; }
function available() {
    try { probe('optional'); return true; }
    catch (_) { return false; }
}
if (available()) {
    allocArray = function(n) { return probe(n, 1); };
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
