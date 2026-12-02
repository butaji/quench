// A Number's text (Number::toString): the fewest digits that read back as the value, laid out by its exponent as an
// integer, a fraction, `0.` and zeros, or exponential; `String(x)` and a concatenation's part write the same text.
const n = +process.argv[process.argv.length - 1];
const third = n / 3;
console.log(third, -n / 4, n * 0.1, 1 / n, n / 1e7, n * 1e20, n * 1e21, n / 3e9, 0 * n, n * 2.5);
console.log("third " + third + " tenth " + n / 100, String(n / 8));
var sum = 0;
for (var i = 1; i <= n; i++) sum = sum + 1 / i;
console.log("harmonic", sum);
