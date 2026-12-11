// OPS_PER_ITER=200000
// Primitive (S13, generator in a hot loop): a generator advances an integer state in its own hot loop and yields each
// value to a for-of consumer. Each yield is a suspension and each resume a re-entry at the PC in the shared frame.
function* stream(limit) {
  var x = 1;
  for (var i = 0; i < limit; i++) {
    x = (Math.imul(x, 31) + i) | 0;
    yield x;
  }
}
function runIter() {
  var acc = 0;
  for (var v of stream(200000)) acc = (acc + v) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p77_generator_loop " + sum);
