function Left(v) { this.v = v; }
function Right(v) { this.v = v; this.w = v + 1; }
function Holder(by) { this.by = by; }
function Bare() { this.k = 1; }
function probe(c) {
  var b = c.by;
  return b === void 0 ? 1 : 0;
}
var cells = [new Bare(), new Holder(new Left(1)), new Holder(new Right(2)), new Holder(null)];
var n = 0;
var trips = 40 + process.argv.length - process.argv.length;
for (var i = 0; i < trips; i++) n += probe(cells[i & 3]);
console.log(n);
