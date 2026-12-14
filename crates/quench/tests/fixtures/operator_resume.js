// The same register destination receives an immediate result or a coercion result.
// A throw during the right conversion must leave the caller's assignment undone.
function add(a, b) {
    let result = a + b;
    return result * 2;
}
function run(a, b) {
    let result = 17;
    try {
        result = add(a, b);
    } catch (e) {
        return e.message + "/" + result;
    }
    return result;
}
let sum = 0;
for (let i = 0; i < 5000; ++i) sum += run(i, 1);
console.log(sum, run(2147483647, 1), Object.is(run(-0, -0), -0));
let order = "";
const left = { valueOf() { order += "L"; return 2; } };
const right = { valueOf() { order += "R"; throw new Error("stop"); } };
console.log(run(left, right), order);
console.log(run(left, "3"), order, run(4, 5));
