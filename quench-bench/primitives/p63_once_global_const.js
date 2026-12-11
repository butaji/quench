// OPS_PER_ITER=1000000
// Primitive: a hot method reads Dir.FORWARD and Dir.BACKWARD from a global object assigned once, whose fields are never
// written again, to choose one of two fields. Dir is a top-level var (deltablue's Direction), so each read is a global
// cell load unless the once-assigned object folds to its constants.
var Dir = { FORWARD: 1, BACKWARD: 2 };
function Edge(dir, a, b) { this.dir = dir; this.a = a; this.b = b; }
Edge.prototype.pick = function () { return this.dir === Dir.FORWARD ? this.b : this.a; };
function runIter() {
  var edges = [new Edge(Dir.FORWARD, 1, 2), new Edge(Dir.BACKWARD, 3, 4)];
  var acc = 0;
  for (var j = 0; j < 1000000; j++) acc = (acc + edges[j & 1].pick()) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p63_once_global_const " + sum);
