// NavierStokes, last loop of `project`: `u[i] -= w * (p[i + 1] - p[i - 1])` for two grids. One step: one cell of 64 x 64.
var W = 64, RS = W + 2, N = RS * RS;

function subtract(u, v, p, wScale, hScale) {
  for (var j = 1; j <= W; j++) {
    var prevPos = j * RS - 1, currentPos = j * RS, nextPos = j * RS + 1, prevRow = (j - 1) * RS, nextRow = (j + 1) * RS;
    for (var i = 1; i <= W; i++) {
      u[++currentPos] -= wScale * (p[++nextPos] - p[++prevPos]);
      v[currentPos] -= hScale * (p[++nextRow] - p[++prevRow]);
    }
  }
}

var u = new Array(N), v = new Array(N), p = new Array(N), sum = 0, rounds = +scriptArgs[1];
for (var k = 0; k < N; k++) {
  u[k] = v[k] = 0;
  p[k] = (k * 7 % 31 - 15) / 64;
}
for (var r = 0; r < rounds; r++) {
  p[r * 13 % N] = (r % 17 - 8) / 32;
  subtract(u, v, p, 0.5, 0.25);
  sum += u[RS + 1 + r % W] + v[RS + 1 + r % W];
}
console.log(Math.floor(sum * 1000));
