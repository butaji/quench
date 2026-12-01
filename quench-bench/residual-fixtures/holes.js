// `new Array(n)` of a known n is a literal of n holes: holes among objects are the objects' word 0, read where
// `undefined` reads as `null` does (a loose test, truthiness), and a store fills one.
function Node(id) { this.id = id; }
function Table(n) { this.slots = new Array(n); }
Table.prototype.put = function (i, node) { this.slots[i] = node; };
Table.prototype.get = function (i) { var t = this.slots[i]; if (t == null) return t; return t; };
var t = new Table(4);
t.put(1, new Node(10)); t.put(3, new Node(30));
var s = 0;
for (var k = 0; k < 4; k++) { var n = t.get(k); if (n != null) s += n.id; else s += 1; if (!n) s += 100; }
console.log("holes", s, t.slots.length);
