// Number.prototype.toFixed and toPrecision as edge rows: ties take the larger digits, a negative that rounds to
// zero keeps its sign, -0 does not, non-finite values and magnitudes past 1e21 write Number::toString, and a carry
// adds a digit (or an exponent).
function show(value) {
  console.log(value.toFixed(0), value.toFixed(2), value.toPrecision(1), value.toPrecision(3), value.toPrecision(21));
}
const n = +process.argv[process.argv.length - 1];
show(n * 0.25);
show(2.5);
show(-1.005);
show(-0.0001);
show(-0);
show(9.995);
show(999.95);
show(0.000099995);
show(123456789.125);
show(1e21);
show(-2.5e22);
show(0 / 0);
show(-1 / 0);
let total = 0;
for (let i = 0; i < n; i++) total += i * 0.1;
console.log("number_format", total.toFixed(3), (total * 1e-9).toPrecision(5));
