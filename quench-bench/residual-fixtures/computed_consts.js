// Module constants computed from others (`A | B`, `~C`) are one value each, so their reads fold to constants, and a
// small method that reads them and makes a call unfolds into its caller: the call is the caller's own.
var RUNNABLE = 1, SUSPENDED = 2, HELD = 4;
var SUSPENDED_RUNNABLE = SUSPENDED | RUNNABLE;
var NOT_HELD = ~HELD;
function Task(state) { this.state = state; this.runs = 0; }
Task.prototype.work = function () { this.runs = (this.runs + 1) & 15; return this.runs & 7; };
Task.prototype.step = function () {
  if (this.state == SUSPENDED_RUNNABLE) this.state = RUNNABLE; else this.state = this.state & NOT_HELD;
  return this.work();
};
var n = +process.argv[process.argv.length - 1], s = 0;
var a = new Task(3), b = new Task(6), k = 0;
for (var i = 0; i < n; i++) {
  k = (k + 1) & 3;
  if (k == 0) a.state = 6; else a.state = 3;
  s = (s + a.step() + b.step()) & 1023;
  s = (s + (a.state & 7) + (b.state & 7)) & 1023;
}
console.log("consts " + s);
