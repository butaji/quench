// OPS_PER_ITER=1000000
// Primitive: monomorphic prototype method calls shaped like richards' addTo, queue and isHeldOrSuspended.
// One op = one method call (5 per round, 200000 rounds per outer iteration).
function Packet(link, id) { this.link = link; this.id = id; }
Packet.prototype.addTo = function (queue) {
  this.link = null;
  if (queue == null) return this;
  var peek, next = queue;
  while ((peek = next.link) != null) next = peek;
  next.link = this;
  return queue;
};
function Tcb(state) { this.state = state; }
Tcb.prototype.isHeld = function () { return (this.state & 4) !== 0; };
Tcb.prototype.isHeldOrSuspended = function () { return (this.state & 5) !== 0 || this.state === 2; };
function runIter() {
  var tcb = new Tcb(0), ps = [new Packet(null, 0), new Packet(null, 1), new Packet(null, 2)];
  var c = 0;
  for (var r = 0; r < 200000; r++) {
    tcb.state = r & 7;
    if (tcb.isHeldOrSuspended()) c = (c + 1) | 0;
    if (tcb.isHeld()) c = (c + 2) | 0;
    var q = ps[0].addTo(null);
    q = ps[1].addTo(q);
    q = ps[2].addTo(q);
    c = (c + q.link.id) | 0;
  }
  return c;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p3_mono_call " + sum);
