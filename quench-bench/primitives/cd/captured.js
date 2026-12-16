function each(callback, value) {
    return callback(value);
}
function test(receiver, i) {
    return each(function(value) {
        return value < receiver.limit;
    }, i);
}
const receiver = {};
receiver.limit = process.argv[3] ? 999998 : 1000003;
const n = process.argv[2] ? 2000000 : 0;
let total = 0;
for (let i = 1; i <= n; ++i) {
    if (test(receiver, i)) total ^= i;
}
console.log(total);
