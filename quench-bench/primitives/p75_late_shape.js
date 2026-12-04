// OPS_PER_ITER=1500000
// Primitive (S11, shape transition after compile): four Pt objects start with fields x and y, and sumAt reads them in a
// hot loop. Half-way through each run the objects gain a field z, so their shape changes after sumAt has been
// compiled against the {x, y} shape. The dependent unit must be repatched when the shape changes.
function Pt(x, y) { this.x = x; this.y = y; }
function sumAt(pts, from, to) {
  var s = 0;
  for (var i = from; i < to; i++) { var p = pts[i & 3]; s = (s + p.x * 2 + p.y) | 0; }
  return s;
}
function sumZ(pts, from, to) {
  var s = 0;
  for (var i = from; i < to; i++) s = (s + pts[i & 3].z) | 0;
  return s;
}
function runIter() {
  var pts = [new Pt(1, 2), new Pt(3, 4), new Pt(5, 6), new Pt(7, 8)];
  var acc = sumAt(pts, 0, 500000);
  for (var k = 0; k < 4; k++) pts[k].z = k * 10 + 1;
  acc = (acc + sumAt(pts, 0, 500000)) | 0;
  acc = (acc + sumZ(pts, 0, 500000)) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p75_late_shape " + sum);
