// An activation can enter the same loop with a different array and length.
// An indexed miss must recover the current receiver before invoking a getter.
function sum(initial, second) {
    let values = initial;
    function replace(next) { values = next; }
    let total = 0;
    for (let run = 0; run < 40; ++run) {
        for (let i = 0; i < values.length; ++i) total += values[i].n;
        replace(run % 2 ? initial : second);
    }
    return total;
}
function records(n, value) {
    const result = [];
    for (let i = 0; i < n; ++i) result.push({n: value});
    return result;
}
const a = records(512, 1);
const b = records(257, 2);
console.log(sum(a, b));
b.length = 64;
console.log(sum(b, a));
let calls = 0;
Object.defineProperty(b, 17, { get() { ++calls; return {n: 9}; } });
console.log(sum(a, b), calls);
