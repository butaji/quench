function Tcb(state) { this.state = state; }
Tcb.prototype.held = function () { return (this.state & 4) !== 0; };
function other() { return (this.state & 1) !== 0; }
function count(steps) {
  var t = new Tcb(0);
  var c = 0;
  for (var r = 0; r < steps; r++) {
    t.state = r & 7;
    if (r === 50000) Tcb.prototype.held = other;
    if (t.held()) c = (c + 1) | 0;
  }
  return c;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var k = 0; k < 1; k++) sum = (sum + count(n)) | 0;
console.log("redefine " + sum);
