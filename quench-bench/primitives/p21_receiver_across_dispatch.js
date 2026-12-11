// OPS_PER_ITER=1000000
// Primitive: a loop in a method keeps its receiver live across a call it cannot inline (a method of three
// classes, dispatched through a table) and stores to it each iteration (richards' Scheduler.schedule). The
// receiver arrives in an argument register, which the call clobbers: it must move once into a callee-saved
// register and stay there for the whole loop, as C keeps `s`, with no copies on each pass.
// The scheduler is one global object, as richards' is, and the walk is too long to unfold into its caller
// (it counts and skips held nodes, as schedule does), so it takes the scheduler as its receiver argument.
// One op = one loop iteration (one call); 1000 passes over a 1000-node ring per outer iteration.
function A(id, link) { this.id = id; this.link = link; this.hits = 0; }
A.prototype.visit = function (s) { this.hits = (this.hits + 1) & 0xffff; return this.link; };
function B(id, link) { this.id = id; this.link = link; this.hits = 0; }
B.prototype.visit = function (s) { this.hits = (this.hits + 2) & 0xffff; return this.link; };
function C(id, link) { this.id = id; this.link = link; this.hits = 0; }
C.prototype.visit = function (s) { this.hits = (this.hits + 3) & 0xffff; return this.link; };
function Sched() { this.current = null; this.last = 0; this.count = 0; this.held = 0; }
Sched.prototype.walk = function (head) {
  var sum = 0;
  for (var w = 0; w < 1000; w++) {
    var t = head;
    while (t != null) {
      if (t.hits == 0xffff) {
        this.held = this.held + 1;
        t = t.link;
        continue;
      }
      this.count = (this.count + 1) & 0xfffffff;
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
  for (var k = 0; k < 1000; k++) {
    var m = k % 3;
    head = m == 0 ? new A(k, head) : m == 1 ? new B(k, head) : new C(k, head);
  }
  return (sched.walk(head) + sched.last) | 0;
}
var sched = new Sched();
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p21_receiver_across_dispatch " + total);
