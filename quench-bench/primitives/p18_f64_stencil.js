// OPS_PER_ITER=983040
// Primitive: navier-stokes.js lin_solve inner loop (Gauss-Seidel over a flat Array of doubles with rowSize = width + 2): x[i] = (x0[i] + a*(x[i-1]+x[i+1]+x[i-rowSize]+x[i+rowSize]))/c. One op = one cell update (64x64 cells x 240 sweeps per outer iteration).
var WIDTH = 64, HEIGHT = 64, ROW = WIDTH + 2, SIZE = ROW * (HEIGHT + 2), SWEEPS = 240;
function runIter() {
  var x = new Array(SIZE), x0 = new Array(SIZE);
  for (var i = 0; i < SIZE; i++) {
    x[i] = 0.0;
    x0[i] = ((i * 37) % 101) / 101;
  }
  var a = 0.2, c = 1.8;
  for (var k = 0; k < SWEEPS; k++) {
    for (var j = 1; j <= HEIGHT; j++) {
      var row = j * ROW;
      for (var t = 1; t <= WIDTH; t++) {
        var p = row + t;
        x[p] = (x0[p] + a * (x[p - 1] + x[p + 1] + x[p - ROW] + x[p + ROW])) / c;
      }
    }
  }
  var sum = 0;
  for (var i = 0; i < SIZE; i++) sum += x[i];
  return (sum * 1000) | 0;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p18_f64_stencil " + sum);
