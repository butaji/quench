// OPS_PER_ITER=20000
// Primitive (S9, throw across tiers): each row walk calls rowSum, which calls parseCell 64 times. parseCell throws the
// first value divisible by 13, which unwinds rowSum and lands in runIter's catch. The throw is a jump inside a unit
// and a leave at the PC when it crosses the rowSum unit boundary.
function parseCell(v) {
  if (v % 13 === 0) throw v;
  return v * 3 + 1;
}
function rowSum(base) {
  var s = 0;
  for (var c = 0; c < 64; c++) s = (s + parseCell(base + c)) | 0;
  return s;
}
function runIter() {
  var acc = 0;
  for (var r = 0; r < 20000; r++) {
    try { acc = (acc + rowSum(r * 64)) | 0; }
    catch (e) { acc = (acc + e) | 0; }
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p73_throw_across " + sum);
