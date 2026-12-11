// An object passed to calls that only read its fields (one that loops, so it is not unfolded, and one that passes it
// on recursively) stays in its maker's frame; one passed where the callee keeps it escapes as before.
function Point(x, y) { this.x = x; this.y = y; }
function weigh(p, times) { var s = 0; for (var k = 0; k < times; k++) { s = (s + p.x * k + p.y) | 0; } return s; }
function deep(p, k) { return k === 0 ? p.x - p.y : deep(p, k - 1) + 1; }
var kept = [];
function keep(p) { kept.push(p); return p.x; }
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i = (i + 1) | 0) {
  var p = new Point(i, i & 7);
  total = (total + weigh(p, 3) + deep(p, 2)) | 0;
  if ((i & 1023) === 0) total = (total + keep(new Point(i, 1))) | 0;
}
console.log("confined_argument", total, kept.length, kept[kept.length - 1].y);
