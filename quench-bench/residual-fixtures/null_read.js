function Cell(link, id) { this.link = link; this.id = id; }
function walk(steps) {
  var p = new Cell(new Cell(null, 2), 1);
  var s = 0;
  for (var i = 0; i < steps; i++) { s = (s + p.id) | 0; p = p.link; }
  return s;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var k = 0; k < 1; k++) sum = (sum + walk(n)) | 0;
console.log("null_read " + sum);
