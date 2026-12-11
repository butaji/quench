// A field that is `null` until a later store makes it an int32 (richards' `currentId`), copied into another object's
// field and used as a key: an int32 or absent, a binary64 with NaN for `null`. A store of `null` writes the NaN, and an
// element read at the key reads the element at its int32, or `undefined` where it is absent (a select, no branch).
var IDS = 4;
function Task(id) { this.id = id; }
function Packet(id) { this.id = id; }
function Scheduler() {
  this.blocks = new Array(IDS);
  this.currentId = null;
}
Scheduler.prototype.add = function (id) { this.blocks[id] = new Task(id); };
Scheduler.prototype.run = function (id) { this.currentId = this.blocks[id].id; };
Scheduler.prototype.queue = function (packet) {
  var t = this.blocks[packet.id];
  if (t == null) return 0;
  packet.id = this.currentId;
  return t.id + 1;
};
var n = +process.argv[process.argv.length - 1], s = 0;
for (var round = 0; round < n; round++) {
  var sc = new Scheduler();
  sc.add(1); sc.add(2);
  var p = new Packet(2);
  var early = sc.queue(p);
  var none = sc.queue(p);
  sc.run(1);
  var q = new Packet(2);
  s = early * 100 + none * 10 + sc.queue(q) + sc.queue(q);
}
console.log("null_id " + s);
