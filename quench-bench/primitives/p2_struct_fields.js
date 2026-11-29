// OPS_PER_ITER=1000000
// Primitive: new Node(link, val), field reads/writes, and a list walk `while (p != null) p = p.link`.
// One op = one node visit (val read, val write, link load); 1000 walks x 1000 nodes per outer iteration.
function Node(link, val) { this.link = link; this.val = val; }
function runIter() {
  var head = null;
  for (var k = 0; k < 1000; k++) head = new Node(head, k);
  var sum = 0;
  for (var w = 0; w < 1000; w++) {
    var p = head;
    while (p != null) {
      sum = (sum + p.val) | 0;
      p.val = (p.val + 1) & 0xffff;
      p = p.link;
    }
  }
  return sum;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p2_struct_fields " + total);
