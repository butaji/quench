// OPS_PER_ITER=516000
// Primitive: a recursive walk over a null-terminated cons list (lengthRec, one call per cell plus the null call), built
// by a constructor loop. Compiled recursion over objects: each call's native frames stack up with the recursion depth.
function Cell(car, cdr) { this.car = car; this.cdr = cdr; }
function build(n) { var l = null; for (var i = 0; i < n; i++) l = new Cell(i, l); return l; }
function lengthRec(l) { return l === null ? 0 : 1 + lengthRec(l.cdr); }
function runIter() {
  var s = 0, l = build(128);
  for (var r = 0; r < 4000; r++) s = (s + lengthRec(l)) | 0;
  return s;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p65_nullable_walk " + sum);
