// OPS_PER_ITER=1000000
// Primitive (S18, eval in an otherwise hot program): hotKernel is a numeric loop that dominates the run. coldConfig
// uses direct eval, is called once at the end, and should stay interpreted without affecting hotKernel's tier.
function hotKernel(n) {
  var acc = 0;
  for (var i = 0; i < n; i++) acc = (acc + Math.imul(i, i ^ 0x5bd1)) | 0;
  return acc;
}
function coldConfig(src) { return eval(src); }
function runIter() { return hotKernel(1000000); }
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
sum = (sum + coldConfig("7 * 6")) | 0;
console.log("p81_eval_island " + sum);
