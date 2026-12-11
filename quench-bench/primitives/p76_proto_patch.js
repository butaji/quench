// OPS_PER_ITER=1000000
// Primitive (S12, prototype method replaced at run time): c.bump is called in a hot loop, then Counter.prototype.bump
// is replaced with a different method for a second hot loop, and the original is restored at the end of the run. The
// call site in runIter has to be repatched to the new method, and back, without leaving stale code.
function Counter(v) { this.v = v; }
Counter.prototype.bump = function (x) { return (this.v + x) | 0; };
function runIter() {
  var c = new Counter(3);
  var orig = Counter.prototype.bump;
  var acc = 0;
  for (var j = 0; j < 500000; j++) acc = (acc + c.bump(j)) | 0;
  Counter.prototype.bump = function (x) { return (this.v * 2 + x) | 0; };
  for (var j = 0; j < 500000; j++) acc = (acc + c.bump(j)) | 0;
  Counter.prototype.bump = orig;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p76_proto_patch " + sum);
