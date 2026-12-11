// OPS_PER_ITER=200000
// Primitive (repeated receiver guard, the richards scheduler's pattern): each step reads four fields of one receiver
// and writes one. Every access is on the same object, so a tier that checks the receiver's tag and shape once at
// the edge pays one check per step; one that re-checks each access pays four or five.
function Tcb(id, link) { this.id = id; this.link = link; this.state = 0; this.count = 0; }
function step(t, k) {
  t.count = (t.count + t.id + k) | 0;
  t.state = (t.state ^ (t.count & 7)) | 0;
  var s = (t.id + t.state + t.count) | 0;
  return (s + t.state) | 0;
}
function runIter() {
  var a = new Tcb(3, null);
  var b = new Tcb(5, a);
  var acc = 0;
  for (var k = 0; k < 200000; k++) {
    acc = (acc + step(k & 1 ? a : b, k)) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p83_repeated_field_guard " + sum);
