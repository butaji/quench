// OPS_PER_ITER=1000000
// Primitive (S8, allocation-heavy loop with GC): each step allocates a Box and a pair array, stores the pair in a ring
// of 64 slots (so the previous occupant dies), and reads it back. Allocation is the safepoint; the loop's live values
// (acc, j, ring) must survive a collection that moves nothing but may run in the middle of the unit.
function Box(v) { this.v = v; }
function runIter() {
  var ring = new Array(64).fill(null);
  var acc = 0;
  for (var j = 0; j < 1000000; j++) {
    var slot = j & 63;
    var old = ring[slot];
    if (old !== null) acc = (acc + old[1]) | 0;
    var b = new Box(j);
    ring[slot] = [b, j ^ 5];
    acc = (acc + ring[slot][0].v) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p72_alloc_gc_loop " + sum);
