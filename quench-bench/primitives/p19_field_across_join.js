// OPS_PER_ITER=1000000
// Primitive: a field read once and reused across an if/else join and a store to another object's field
// (richards' scheduler: `t.state` tested, `sched.current = t.id` stored, `t.state` tested again).
// One op = one task visit; 1000 passes over a 1000-task ring per outer iteration.
function Task(id, link) { this.link = link; this.id = id; this.state = id & 7; }
function Sched() { this.current = 0; this.held = 0; }
function runIter() {
  var head = null;
  for (var k = 0; k < 1000; k++) head = new Task(k, head);
  var s = new Sched();
  var sum = 0;
  for (var w = 0; w < 1000; w++) {
    var t = head;
    while (t != null) {
      if ((t.state & 4) != 0) {
        s.held = s.held + 1;
      } else if (t.state == 2) {
        sum = (sum + 3) | 0;
      } else {
        s.current = t.id;
        if (t.state == 3) sum = (sum + t.id) | 0;
      }
      t = t.link;
    }
  }
  return (sum + s.held + s.current) | 0;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p19_field_across_join " + total);
