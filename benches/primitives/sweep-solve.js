// NavierStokes, `lin_solve` with a 1 and c 4 on a 32 by 32 grid: 10 sweeps, each followed by set_bnd, as in the program.
// One step is one cell of one sweep: it becomes x0 plus its neighbours, with lastX carried along the row.
var W = 32, RS = 34, H = 32, ITER = 10;

function setBnd(b, x) {
  var i, j;
  if (b === 1) {
    for (i = 1; i <= W; i++) {
      x[i] = x[i + RS];
      x[i + (H + 1) * RS] = x[i + H * RS];
    }
    for (j = 1; i <= H; i++) {
      x[j * RS] = -x[1 + j * RS];
      x[(W + 1) + j * RS] = -x[W + j * RS];
    }
  } else if (b === 2) {
    for (i = 1; i <= W; i++) {
      x[i] = -x[i + RS];
      x[i + (H + 1) * RS] = -x[i + H * RS];
    }
    for (j = 1; j <= H; j++) {
      x[j * RS] = x[1 + j * RS];
      x[(W + 1) + j * RS] = x[W + j * RS];
    }
  } else {
    for (i = 1; i <= W; i++) {
      x[i] = x[i + RS];
      x[i + (H + 1) * RS] = x[i + H * RS];
    }
    for (j = 1; j <= H; j++) {
      x[j * RS] = x[1 + j * RS];
      x[(W + 1) + j * RS] = x[W + j * RS];
    }
  }
  var maxEdge = (H + 1) * RS;
  x[0] = 0.5 * (x[1] + x[RS]);
  x[maxEdge] = 0.5 * (x[1 + maxEdge] + x[H * RS]);
  x[W + 1] = 0.5 * (x[W] + x[(W + 1) + RS]);
  x[(W + 1) + maxEdge] = 0.5 * (x[W + maxEdge] + x[(W + 1) + H * RS]);
}

function linSolve(b, x, x0, a, c) {
  var invC = 1 / c;
  for (var k = 0; k < ITER; k++) {
    for (var j = 1; j <= H; j++) {
      var lastRow = (j - 1) * RS, currentRow = j * RS, nextRow = (j + 1) * RS;
      var lastX = x[currentRow];
      ++currentRow;
      for (var i = 1; i <= W; i++)
        lastX = x[currentRow] = (x0[currentRow] + a * (lastX + x[++currentRow] + x[++lastRow] + x[++nextRow])) * invC;
    }
    setBnd(b, x);
  }
}

var x = [], x0 = [], rounds = +scriptArgs[1], total = 0;
for (var k = 0; k < RS * RS; k++) {
  x[k] = 0;
  x0[k] = (k % 17) * 0.25;
}
for (var r = 0; r < rounds; r++) linSolve(r % 3, x, x0, 1, 4);
for (k = 0; k < RS * RS; k++) total += x[k];
console.log(Math.floor(total * 1000000));
