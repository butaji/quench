// OPS_PER_ITER=1000000
// Primitive: tight int32 loop with bit ops and branches. One op = one loop iteration (1000000 per outer iteration).
function runIter() {
  var a = 0x9e37, c = 0;
  for (var i = 0; i < 1000000; i++) {
    a = ((a << 5) ^ (a >>> 3) ^ i) | 0;
    if ((a & 0x100) !== 0) c = (c + 1) | 0;
    else c = (c ^ i) | 0;
  }
  return (a + c) | 0;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p1_int_loop " + sum);
