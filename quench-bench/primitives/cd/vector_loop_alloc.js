function vectorAdvance(elem) {
    if (this.storage == null) this.storage = {n: 7};
}
function vectorSize() {
    return this.last_idx - this.first_idx;
}
function makeVector() {
    return {
        storage: null,
        first_idx: 1,
        last_idx: 1,
        advance: vectorAdvance,
        size: vectorSize
    };
}
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
const v = makeVector();
for (let i = 1; i <= n; ++i) {
    v.advance(i);
}
if (n > 0) console.log(v.storage.n); else console.log(0);
