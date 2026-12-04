// OPS_PER_ITER=1000000
// Primitive: a loop in a method that keeps its receiver live across a call each iteration and stores to it
// (richards' Scheduler.schedule: `this.currentTcb = tcb; tcb = tcb.run()`). The receiver must stay in one
// callee-saved register for the whole loop, as C keeps `s`.
// One op = one loop iteration (one call); 1000 passes over a 1000-node ring per outer iteration.
function Node(id, link) { this.id = id; this.link = link; this.hits = 0; }
Node.prototype.visit = function (s) { this.hits = (this.hits + 1) & 0xffff; return this.link; };
function Sched() { this.current = null; this.last = 0; }
Sched.prototype.walk = function (head) {
  var sum = 0;
  for (var w = 0; w < 1000; w++) {
    var t = head;
    while (t != null) {
      this.current = t;
      this.last = t.id;
      sum = (sum + t.id) | 0;
      t = t.visit(this);
    }
  }
  return sum;
};
function runIter() {
  var head = null;
  for (var k = 0; k < 1000; k++) head = new Node(k, head);
  var s = new Sched();
  return (s.walk(head) + s.last) | 0;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p20_receiver_across_call " + total);
