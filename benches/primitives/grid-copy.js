// NavierStokes, lin_solve2(a=0,c=1): copy both interior fields, then apply their boundaries.
var n = 128, row = n + 2, size = row * row, rounds = +scriptArgs[1];
function boundary(b, x) {
  for (var i = 1; i <= n; i++) {
    x[i] = b === 2 ? -x[i + row] : x[i + row];
    x[i + (n + 1) * row] = b === 2 ? -x[i + n * row] : x[i + n * row];
  }
  if (b !== 1) for (var j = 1; j <= n; j++) {
    x[j * row] = x[1 + j * row];
    x[(n + 1) + j * row] = x[n + j * row];
  }
  var edge = (n + 1) * row;
  x[0] = 0.5 * (x[1] + x[row]);
  x[edge] = 0.5 * (x[1 + edge] + x[n * row]);
  x[n + 1] = 0.5 * (x[n] + x[n + 1 + row]);
  x[n + 1 + edge] = 0.5 * (x[n + edge] + x[n + 1 + n * row]);
}
function solve2(x, x0, y, y0) {
  for (var j = 1; j <= n; j++) {
    var p = j * row + 1;
    for (var i = 0; i < n; i++, p++) {
      x[p] = x0[p];
      y[p] = y0[p];
    }
  }
  boundary(1, x);
  boundary(2, y);
}
var x = [], x0 = [], y = [], y0 = [];
for (var i = 0; i < size; i++) { x[i] = 0; y[i] = 0; x0[i] = (i % 17) * 0.25; y0[i] = (i % 13) * 0.5; }
for (var r = 0; r < rounds; r++) { x0[5000] += 0.25; y0[9000] -= 0.5; solve2(x, x0, y, y0); }
var checksum = 0; for (var i = 0; i < size; i++) checksum += x[i] * (i % 7 + 1) + y[i] * (i % 11 + 1); console.log(Math.floor(checksum * 1e3));
