// Indexed stores into a fixed array literal (SetIndex) at ids a range bounds into it, and a store to a
// maybe-null object: the residual's element store row and its null-page store.
var A = 0, B = 1, C = 2, D = 3, E = 4, F = 5;
function Node(id, weight) { this.id = id; this.weight = weight; this.next = null; }
function Table() { var z = null; this.slots = [z, z, z, z, z, z]; this.last = null; }
Table.prototype.put = function (id, weight) {
  var node = new Node(id, weight);
  this.slots[id] = node;
  if (this.last != null) this.last.next = node;
  this.last = node;
};
Table.prototype.get = function (id) { return this.slots[id]; };
Node.prototype.mark = function (by) { this.weight = this.id + by; };
var n = +process.argv[process.argv.length - 1], s = 0;
for (var round = 0; round < n; round++) {
  var t = new Table();
  t.put(A, 1); t.put(B, 2); t.put(C, 3); t.put(D, 4); t.put(E, 5); t.put(F, 6);
  for (var id = 0; id < 6; id++) t.get(id).mark(7);
  t.put(C, 9);
  s = t.get(A).weight + t.get(F).weight + t.get(C).weight + t.get(B).next.weight;
}
console.log("index_store " + s);
