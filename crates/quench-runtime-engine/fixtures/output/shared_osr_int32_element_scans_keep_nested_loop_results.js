// forms: Specialized, Compiled
// A nested loop reads arrays entry scanned to hold only `i32`s, without a tag guard
// per read: a double, a hole past a grown length and a negative zero each fail the
// scan, which widens the array's reads for the next compilation; results match Node.

function run(a, w, n) {
  var s = 0;
  for (var i = 0; i < n; i++) {
    for (var j = 0; j < a.length; j++) { s = (s + a[j] * (i + 1)) | 0; w[j] = (w[j] + a[j]) | 0; }
  }
  return s;
}
var out = [];
for (var k = 0; k < 400; k++) {
  var a = [], w = [];
  for (var j = 0; j < 30; j++) { a.push((j * 7 + k) | 0); w.push(j); }
  if (k == 300) a[5] = 2.5;
  if (k == 350) { a.length = 40; }
  if (k == 370) a[3] = -0;
  out.push(run(a, w, 20), w[7], w[29]);
}
var h = 0; for (var i = 0; i < out.length; i++) h = (h * 31 + (out[i] | 0) + (out[i] !== out[i] ? 7 : 0)) | 0;
print(h + " " + out.slice(-6).join(","));
    
// expect: -2093528250 3146850,8947,12049,3153150,8967,12069
