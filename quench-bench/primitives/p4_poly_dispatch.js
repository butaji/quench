// OPS_PER_ITER=500000
// Primitive: closed-set polymorphic call over 4 classes. Holder.run calls this.task.run(packet)
// (richards' TaskControlBlock.run shape); the task.run site sees all four classes.
// One op = one holder.run call; 500000 per outer iteration.
function IdleTask(seed) { this.v = seed; }
IdleTask.prototype.run = function (p) { this.v = (this.v + p) & 0xffff; return this.v; };
function DeviceTask(seed) { this.v = seed; }
DeviceTask.prototype.run = function (p) { this.v = (this.v ^ p) & 0xffff; return this.v + 1; };
function WorkerTask(seed) { this.v = seed; }
WorkerTask.prototype.run = function (p) { this.v = (this.v + (p & 7)) & 0xffff; return this.v >> 1; };
function HandlerTask(seed) { this.v = seed; }
HandlerTask.prototype.run = function (p) { this.v = (this.v + p * 3) & 0xffff; return this.v & 0xff; };
function Holder(task) { this.task = task; }
Holder.prototype.run = function (packet) { return this.task.run(packet); };
function runIter() {
  var h = [new Holder(new IdleTask(1)), new Holder(new DeviceTask(2)),
           new Holder(new WorkerTask(3)), new Holder(new HandlerTask(4))];
  var acc = 0;
  for (var j = 0; j < 500000; j++) acc = (acc + h[j & 3].run(j)) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p4_poly_dispatch " + sum);
