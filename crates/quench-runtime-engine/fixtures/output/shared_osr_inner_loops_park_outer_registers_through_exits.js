// forms: Specialized, Compiled
// The inner loop names none of `p`, `q`, `t`, `u` and parks them (`Parking`); its exit and a
// guard leaving inside it (a double, then a string element) give them back. Results match Node.

function run(a, n) {
  var s = 0, p = 1, q = 2, t = 3, u = 4;
  for (var i = 0; i < n; i++) {
    p = (p * 3 + i) | 0; q = (q + p) | 0; t = (t ^ q) | 0; u = (u + t * 2) | 0;
    var c = 0;
    for (var j = 0; j < a.length; j++) { c = (c + a[j] * j) | 0; }
    s = (s + c + p + q + t + u) | 0;
  }
  return s + "," + p + "," + q + "," + t + "," + u;
}
var out = [];
for (var k = 0; k < 300; k++) {
  var a = []; for (var j = 0; j < 20; j++) a.push((j * 5 + k) | 0);
  if (k == 250) a[7] = 1.5;
  if (k == 270) a[9] = "x";
  out.push(run(a, 15));
}
print(out.slice(-3).join(";") + " " + out[100] + " " + out[250] + " " + out[270]);
    
// expect: 215270622,17936126,26904137,20245649,70677662;215273472,17936126,26904137,20245649,70677662;215276322,17936126,26904137,20245649,70677662 214709172,17936126,26904137,20245649,70677662 215106897,17936126,26904137,20245649,70677662 214990047,17936126,26904137,20245649,70677662
