// NavierStokes, `queryUI`: `u[i] = v[i] = d[i] = 0` over three whole fields, whose size is a variable of the function around. One step: one cell of each, 66 x 66.
function Field() {
  var size = 0;
  function clear(d, u, v) {
    for (var i = 0; i < size; i++) u[i] = v[i] = d[i] = 0.0;
  }
  this.set = function (n) { size = n; };
  this.clear = clear;
}

var N = 4356, d = new Array(N), u = new Array(N), v = new Array(N), sum = 0, rounds = +scriptArgs[1], field = new Field();
field.set(N);
for (var k = 0; k < N; k++) d[k] = u[k] = v[k] = 0.5;
for (var r = 0; r < rounds; r++) {
  u[r % N] = v[r * 7 % N] = d[r * 13 % N] = 1.5;
  field.clear(d, u, v);
  sum += r % 5 + u[r % N] + v[r * 7 % N] + d[r * 13 % N];
}
console.log(sum);
