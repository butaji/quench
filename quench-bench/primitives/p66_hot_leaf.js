// OPS_PER_ITER=1000000
// Primitive (S1, straight-line hot function): mix is a leaf with no loop and no calls, called once per step of a hot
// caller loop. The picker should compile mix as its own unit (u-jit per function) and the caller calls it directly.
function mix(a, b) {
  var h = (a ^ (b * 31)) | 0;
  h = (h + (h << 7) - (h >>> 3)) | 0;
  return h ^ (a + b);
}
function runIter() {
  var acc = 0;
  for (var j = 0; j < 1000000; j++) acc = (acc + mix(j, acc)) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p66_hot_leaf " + sum);
