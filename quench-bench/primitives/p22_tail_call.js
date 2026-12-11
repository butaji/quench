// OPS_PER_ITER=1000000
// Primitive: a method that ends by returning another method's result (richards' DeviceTask.run ending in
// `return this.scheduler.queue(v)`). The callee is too long to unfold, so the call stays; the caller has nothing
// left to do after it, so it must jump to the callee and keep no frame, as C's sibling call does.
// One op = one call of the caller; 1000 calls per pass, 1000 passes per outer iteration.
function Queue() { this.head = null; this.count = 0; this.held = 0; this.last = 0; this.first = 0; this.total = 0; }
Queue.prototype.add = function (item) {
  if (item.id > 900) {
    this.held = (this.held + 1) & 0xffff;
    return this.head;
  }
  this.count = (this.count + 1) & 0xfffffff;
  item.link = this.head;
  this.last = item.id;
  this.head = item;
  this.total = (this.total + item.id) & 0xfffffff;
  if (this.first == 0) this.first = item.id;
  if (this.count > 100000) this.count = 0;
  return item;
};
function Device(queue) { this.queue = queue; this.pending = null; this.runs = 0; this.idle = 0; this.sets = 0; this.lastSet = 0; }
Device.prototype.run = function (item) {
  this.runs = (this.runs + 1) & 0xfffffff;
  if (item == null) {
    var v = this.pending;
    if (v == null) {
      this.idle = (this.idle + 1) & 0xfffffff;
      return null;
    }
    this.pending = null;
    return this.queue.add(v);
  }
  this.pending = item;
  this.sets = (this.sets + 1) & 0xfffffff;
  this.lastSet = item.id;
  if (this.sets > 100000) this.sets = 0;
  return item;
};
function Item(id) { this.id = id; this.link = null; }
var queue = new Queue();
var device = new Device(queue);
function runIter() {
  var items = [];
  for (var k = 0; k < 1000; k++) items.push(new Item(k));
  var sum = 0;
  for (var w = 0; w < 1000; w++) {
    for (var k = 0; k < 1000; k += 2) {
      device.run(items[k]);
      var r = device.run(null);
      if (r != null) sum = (sum + r.id) | 0;
    }
    queue.head = null;
  }
  return (sum + queue.count + queue.total + device.runs + device.sets) | 0;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p22_tail_call " + total);
