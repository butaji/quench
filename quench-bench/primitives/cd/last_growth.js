function vectorAdvance() {
    if (this.last_idx > this.storage.n) {
        this.storage = {n: 2 * this.storage.n};
    }
    this.storage[this.last_idx] = this.last_idx;
    this.last_idx = this.last_idx + 1;
}
function makeVector() {
    return {storage: {n: 10}, last_idx: 1, advance: vectorAdvance};
}
const n = process.argv[2] ? 21 : 11;
const v = makeVector();
for (let i = 1; i <= n; ++i) v.advance();
console.log(v.storage[n]);
