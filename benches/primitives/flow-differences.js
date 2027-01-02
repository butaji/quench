// NavierStokes, first loop of `project`: what flows into each cell, from four neighbours in two grids. One step: one cell of 64 x 64.
var W = 64, RS = W + 2, N = RS * RS;

function differences(u, v, p, div, h) {
  for (var j = 1; j <= W; j++) {
    var row = j * RS, previousRow = (j - 1) * RS, prevValue = row - 1, currentRow = row, nextValue = row + 1, nextRow = (j + 1) * RS;
    for (var i = 1; i <= W; i++) {
      div[++currentRow] = h * (u[++nextValue] - u[++prevValue] + v[++nextRow] - v[++previousRow]);
      p[currentRow] = 0;
    }
  }
}

var u = new Array(N), v = new Array(N), p = new Array(N), div = new Array(N), sum = 0, rounds = +scriptArgs[1];
for (var k = 0; k < N; k++) {
  u[k] = (k * 7 % 31 - 15) / 64;
  v[k] = (k * 11 % 37 - 18) / 64;
  p[k] = div[k] = 0;
}
for (var r = 0; r < rounds; r++) {
  u[r * 13 % N] += 0.25;
  differences(u, v, p, div, -0.5 / W);
  sum += div[RS + 1 + r % W] + p[RS + 1 + r % W];
}
console.log(Math.floor(sum * 1000));
