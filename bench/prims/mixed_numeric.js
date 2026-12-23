// One numeric site receives both mixed operand orders and two fractions.
function run(n, x, y) {
    let sum = 0;
    for (let i = 0; i < n; ++i) sum += x * y + i * 0.5;
    return sum;
}
console.log(run(20000, 1.5, 2), run(20000, 2, 1.5), run(20000, 1.5, 2.5));
