function vectorAdvance() {
    this.storage[this.last_idx] = 1;
    this.last_idx = this.last_idx + this.storage[this.last_idx];
}
function vectorSize() {
    return this.last_idx - this.first_idx;
}
function makeVector() {
    return {
        storage: {n: 18000},
        first_idx: 1,
        last_idx: 1,
        advance: vectorAdvance,
        size: vectorSize
    };
}
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
const v = makeVector();
for (let i = 1; i <= n; ++i) {
    v.advance();
}
console.log(v.size());
