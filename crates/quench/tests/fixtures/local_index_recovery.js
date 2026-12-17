// A bound read misses at the end. Recovery needs the current array and
// must call the inherited getter once with that array as its receiver.
function sum(a, b) {
    let values = a;
    function swap() { values = values === a ? b : a; }
    let total = 0;
    for (let pass = 0; pass < 20; ++pass) {
        for (let i = 0; i <= n; ++i) total += values[i].n;
        swap();
    }
    return total;
}
const a = [], b = [];
const n = 4096;
for (let i = 0; i < n; ++i) {
    a.push({n: 1});
    b.push({n: 2});
}
let calls = 0;
Object.defineProperty(Array.prototype, n, {
    configurable: true,
    get() {
        ++calls;
        return {n: this === a ? 10 : this === b ? 20 : -1};
    }
});
const result = sum(a, b);
delete Array.prototype[n];
console.log(result, calls);
