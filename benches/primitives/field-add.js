// NavierStokes, `addFields`: `x[i] += dt * s[i]` over a whole field, whose size is a variable of the function around. One step: one cell of 66 x 66.
function Field() {
  var size = 0;
  function add(x, s, dt) {
    for (var i = 0; i < size; i++) x[i] += dt * s[i];
  }
  this.set = function (n) { size = n; };
  this.add = add;
}

var N = 4356, x = new Array(N), s = new Array(N), sum = 0, rounds = +scriptArgs[1], field = new Field();
field.set(N);
for (var k = 0; k < N; k++) {
  x[k] = 0;
  s[k] = (k * 7 % 31 - 15) / 64;
}
for (var r = 0; r < rounds; r++) {
  s[r * 13 % N] = (r % 17 - 8) / 32;
  field.add(x, s, 0.125);
  sum += x[r % N];
}
console.log(Math.floor(sum * 1000));
