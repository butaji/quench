// Number.prototype.toString(radix) of run-time numbers: integers, negatives, fractions, large values, radix 10, NaN.
var n = (process.argv.length & 1) + 1;
console.log((255 * n).toString(16), (n - 4097 * n).toString(2), (0.1 * n).toString(36));
console.log((1e21 * n).toString(10), (3.75 / n).toString(8), Math.sqrt(-n).toString(16));
