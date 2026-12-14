let seen = "";
function test(a, b, c) {
    function visit(label, value) {
        seen += label;
        return value;
    }
    if (!(visit("a", a) && (visit("b", b) || !visit("c", c)))) return "left";
    return "right";
}

for (const [a, b, c] of [[0, 1, 2], ["", true, false], [1, "x", NaN], [1, false, 0], [1, null, 3]]) {
    seen = "";
    console.log(test(a, b, c), seen);
}
let count = 0;
for (let i = 0; i < 10000; ++i) {
    const n = i % 2 ? NaN : i;
    if (!(n < 0) && (n >= 0 || typeof n !== "number")) count++;
}
console.log(count);
