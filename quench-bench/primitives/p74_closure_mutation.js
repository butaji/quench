// OPS_PER_ITER=1000000
// Primitive (S10, closures and captured mutation): makeAcc returns two closures that share one captured total. add
// mutates it on every step and read observes it, so the captured cell is written in the hot loop and must not be
// copied into the closure's own frame once per call.
function makeAcc(step) {
  var total = 0;
  return {
    add: function (x) { total = (total + step * x) | 0; },
    read: function () { return total; }
  };
}
function runIter() {
  var a = makeAcc(3);
  var acc = 0;
  for (var j = 0; j < 1000000; j++) {
    a.add(j & 255);
    acc = (acc + a.read()) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p74_closure_mutation " + sum);
