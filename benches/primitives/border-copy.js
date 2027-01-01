// NavierStokes, `set_bnd` on a 32 by 32 grid with a border: edges copied from inside (negated for b 1 or 2), corners averaged as in the program.
// One step is one call, with b equal to the round mod 3, after one interior cell changes; the program's b 1 branch never runs its left and right loop.
var W = 32, RS = 34, H = 32;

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

var x = [], rounds = +scriptArgs[1], total = 0;
for (var k = 0; k < RS * RS; k++) x[k] = (k % 5) * 0.25;
for (var r = 0; r < rounds; r++) {
  var cell = ((r * 7) % 32 + 1) * RS + (r * 13) % 32 + 1;
  x[cell] += 0.5 + (r % 4) * 0.25;
  setBnd(r % 3, x);
}
for (k = 0; k < RS * RS; k++) total += x[k];
console.log(Math.floor(total * 1000));
