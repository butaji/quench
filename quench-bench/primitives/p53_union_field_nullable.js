// OPS_PER_ITER=250
// Primitive: a field one class of a union holds as an object of one class, where the other class lacks it (a read
// through the union is that object or undefined: a Nullish). deltablue reads a constraint's output this way through a
// receiver that is a union of constraint classes. One op = one probe() call.
function Leaf(v) { this.v = v; }
function Holder(o) { this.link = o; this.k = 1; }
function Bare(v) { this.v = v; this.k = 2; }
function probe(c) {
  var l = c.link;
  return l ? l.v + c.k : c.k;
}
function runIter(r) {
  var cells = [];
  for (var i = 0; i < 16; i++) cells.push((i & 1) ? new Holder(new Leaf(i)) : new Bare(i));
  var acc = 0;
  for (var j = 0; j < 250; j++) acc = (acc + probe(cells[(j + r) & 15])) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter(i)) | 0;
console.log("p53_union_field_nullable " + sum);
