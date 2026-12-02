// `new Array(n)` of a known n is a literal of n holes: holes among objects are the objects' word 0, read where
// `undefined` reads as `null` does (a loose test, truthiness), and a store fills one.
var SLOTS = 4;
function Node(id) { this.id = id; }
function Table() { this.slots = new Array(SLOTS); this.at = 0; }
Table.prototype.put = function (i, node) { this.slots[i] = node; };
// The next slot's weight: the slots in turn, so one read sees every hole and every node.
Table.prototype.weight = function () {
  var i = this.at;
  this.at = (i + 1) & 3;
  var t = this.slots[i];
  if (t == null) return 100;
  return t.id;
};
var n = +process.argv[process.argv.length - 1], s = 0;
for (var round = 0; round < n; round++) {
  var t = new Table();
  t.put(1, new Node(10));
  t.put(3, new Node(30));
  s = t.weight() + t.weight() + t.weight() + t.weight();
}
console.log("holes " + s);
