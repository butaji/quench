// NavierStokes, `advect`: a place between the cells is kept inside the grid and split into its cell and the rest. One step: one place.
var W = 128, M = 1000;

function split(x) {
  var sum = 0, edge = W + 0.5;
  for (var i = 0; i < M; i++) {
    var at = i - x[i];
    if (at < 0.5) at = 0.5;
    else if (at > edge) at = edge;
    var cell = at | 0;
    sum += (at - cell) * (cell + 1);
  }
  return sum;
}

var x = new Array(M), sum = 0, rounds = +scriptArgs[1];
for (var k = 0; k < M; k++) x[k] = (k * 7 % 31) / 64 + (k >> 7) * 128;
for (var r = 0; r < rounds; r++) {
  x[r % M] += 0.25;
  sum += split(x);
}
console.log(Math.floor(sum));
