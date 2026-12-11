// OPS_PER_ITER=64
// Primitive: run makes a fresh closure per call, calls it at once, then reads its parameter k after the call (k & 8
// picks a branch). The closure makes run's activation a window that keeps k as a local, and once the lane inlines
// the closure's leaf into run's view, the window grows; its readers addressed the locals past run's own register
// count, so k read as 0 for every call past the first ~23. One op = one call of run.
function run(k) {
  var f = function (x) { return x + 2; };
  var acc = f(k);
  if (k & 8) acc += 3;
  return acc + k * 1000;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) {
  for (var k = 0; k < 64; k++) sum = (sum + run(k)) | 0;
}
console.log("p56_closure_window_locals " + sum);
