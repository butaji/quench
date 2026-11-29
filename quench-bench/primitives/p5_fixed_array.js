// OPS_PER_ITER=1000000
// Primitive: new Array(4) of int32 accessed as a2[i], and new Array(6) of objects-or-null accessed as blocks[id].
// One op = one array element read or write; 250000 iterations x 4 element ops per outer iteration.
function Blk(v) { this.v = v; }
function runIter() {
  var a2 = new Array(4), blocks = new Array(6), pool = new Array(6);
  for (var k = 0; k < 4; k++) a2[k] = 0;
  for (var k = 0; k < 6; k++) { pool[k] = new Blk(k + 1); blocks[k] = pool[k]; }
  var s = 0;
  for (var i = 0; i < 250000; i++) {
    var x = a2[i & 3];
    a2[i & 3] = (x + i) | 0;
    var id = i % 6, b = blocks[id];
    blocks[id] = b === null ? pool[id] : null;
    if (b !== null) s = (s + b.v) | 0;
  }
  return (s + a2[0] + a2[1] + a2[2] + a2[3] + (blocks[0] === null ? 1 : 0)) | 0;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p5_fixed_array " + sum);
