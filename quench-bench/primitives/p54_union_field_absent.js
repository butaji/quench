// OPS_PER_ITER=250
// Primitive: a field the holders of a union store as a nullable union of two classes (deltablue's determinedBy: a
// constraint or null), read through a receiver union whose Bare class lacks it: the read is a Left, a Right, null, or
// undefined. One op = one probe() call.
function Left(v) { this.v = v; }
function Right(v) { this.v = v; this.w = v + 1; }
function Holder(by) { this.by = by; this.k = 1; }
function Bare(v) { this.k = 2 + (v & 1); }
function probe(c) {
  var b = c.by;
  var r = c.k;
  if (b == null) r += 10;
  if (b === void 0) r += 100;
  if (b != null) r += b.v;
  return r;
}
function runIter(r) {
  var cells = [];
  for (var i = 0; i < 16; i++) {
    if ((i & 3) == 0) cells.push(new Bare(i));
    else if (i & 2) cells.push(new Holder(new Right(i)));
    else cells.push(new Holder(i & 4 ? null : new Left(i)));
  }
  var acc = 0;
  for (var j = 0; j < 250; j++) acc = (acc + probe(cells[(j + r) & 15])) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter(i)) | 0;
console.log("p54_union_field_absent " + sum);
