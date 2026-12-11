// `new Array(n)` holes among int32s: each element an int32 or `undefined`, a binary64 with NaN for the hole. A relation
// that holds proves the int32 (NaN fails it), so it indexes and adds as one; a hole falls through every relation.
var DATA = 4;
function Packet() { this.a1 = 0; this.a2 = new Array(DATA); }
Packet.prototype.fill = function (seed) { for (var i = 0; i < DATA; i++) this.a2[i] = (seed + i) & 3; };
Packet.prototype.next = function () {
  var count = this.a1;
  if (count < DATA) { this.a1 = this.a2[count]; return count + 1; }
  this.a1 = 0;
  return 0;
};
var n = +process.argv[process.argv.length - 1], s = 0;
for (var round = 0; round < n; round++) {
  var full = new Packet(), empty = new Packet();
  full.fill(3);
  empty.a1 = empty.a2[2];
  s = full.next() + full.next() + full.next() + empty.next() + empty.next();
}
console.log("optional " + s);
