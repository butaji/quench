function make(limit) {
    return function(value) {
        return value < limit;
    };
}
const test = make(1000003);
const n = process.argv[2] ? 2000000 : 0;
const offset = process.argv[3] ? 5 : 0;
let total = 0;
for (let i = 1; i <= n; ++i) {
    if (test(i + offset)) total ^= i;
}
console.log(total);
