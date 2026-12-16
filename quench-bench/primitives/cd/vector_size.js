function makeVector(size) {
    return {
        storage: size && size > 0 ? {n: size} : undefined,
        first_idx: 1,
        last_idx: 1
    };
}
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
const v = makeVector();
v.last_idx = n + 1;
console.log(v.last_idx - v.first_idx);
