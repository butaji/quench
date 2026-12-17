const initialSize = 10;
function alloc(n) {
    const t = {};
    t.n = n;
    return t;
}
function advance(elem) {
    if (this.storage == null) this.storage = alloc(initialSize);
    this.last_idx = this.last_idx + 1;
}
function size() {
    return this.last_idx - this.first_idx;
}
function makeVector() {
    return {storage: null, first_idx: 1, last_idx: 1, advance, size};
}

const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
const v = makeVector();
for (let i = 1; i <= n; ++i) v.advance(i);
console.log(v.size());
