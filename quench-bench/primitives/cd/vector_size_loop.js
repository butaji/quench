function vectorSize() {
    return this.last_idx - this.first_idx;
}
function makeVector(size) {
    return {
        storage: size && size > 0 ? {n: size} : undefined,
        first_idx: 1,
        last_idx: 1,
        size: vectorSize
    };
}
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
const v = makeVector();
for (let i = 1; i <= n; ++i) {
    v.last_idx = v.last_idx + 1;
}
console.log(v.size());
