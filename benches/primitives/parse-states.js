// EarleyBoyer, the conf sets of the Earley parser, reduced to one loop: per position an integer vector whose entries v[i+5] chain its states,
// states offered to a set (adjoin), the new ones merged into the old chain at the end of a wave, then walked. One step is one state offered.
var S = 64, P = 8, W = 3, J = 40;
function make_set() {
  var v = [];
  for (var i = 0; i < S + 6; i++) v.push(false);
  v[1] = -3;
  v[2] = -1;
  v[3] = -1;
  v[4] = -1;
  return v;
}
function adjoin(v, i) {
  if (v[i + 5] !== false) return;
  var tail = v[3];
  v[i + 5] = -1;
  v[tail + 5] = i;
  v[3] = i;
}
function merge(v) {
  v[v[1] + 5] = v[4];
  v[1] = v[3];
  v[3] = -1;
  v[4] = -1;
}
function run(rounds) {
  var sum = 0, steps = 0, links = 0;
  for (var r = 0; r < rounds; r++) {
    var sets = [];
    for (var p = 0; p < P; p++) sets.push(make_set());
    for (var k = 0; k < W * J * P; k++) {
      var q = k % P, j = Math.floor(k / P) % J, w = Math.floor(k / (P * J));
      adjoin(sets[q], (j * 17 + q * 9 + w * 23 + r * 5) % S);
      steps++;
      if (j === J - 1 && sets[q][3] !== -1) merge(sets[q]);
    }
    for (var q = 0; q < P; q++) {
      var v = sets[q];
      for (var i = v[2]; i >= 0; i = v[i + 5]) {
        sum = (sum * 3 + i) % 1000003;
        links++;
      }
    }
  }
  return (sum + steps + links * 7) % 1000003;
}
console.log(run(+scriptArgs[1]));
