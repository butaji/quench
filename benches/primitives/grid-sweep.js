// NavierStokes, `lin_solve`: each cell becomes a sum of itself and its four neighbours. The lists begin as whole zeros, as in the program.
function sweep(x, x0, a, c) {
  var row = 130, inv = 1 / c;
  for (var j = 1; j <= 128; j++) {
    var last = (j - 1) * row, cur = j * row, next = (j + 1) * row, left = x[cur];
    ++last;
    for (var i = 1; i <= 128; i++)
      left = x[++cur] = (x0[cur] + a * (left + x[cur + 1] + x[last++] + x[++next])) * inv;
  }
}
var x = [], y = [], rounds = +scriptArgs[1];
for (var i = 0; i < 130 * 130; i++) {
  x[i] = 0;
  y[i] = (i % 17) * 0.25;
}
for (var r = 0; r < rounds; r++) sweep(x, y, 1, 4.5);
console.log(Math.floor(x[5000] * 1e6));
