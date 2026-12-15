// forms: Specialized, Compiled
// A receiver an indexed read loads, moved into its variable, is a tagged value whose
// field reads load natively: inline storage (two fields, negative integers), an object
// whose double moves its values out of inline storage and one of another shape leave
// for the lane; results match Node.

function run(list, n) {
  var s = 0;
  for (var k = 0; k < n; k++) { var o = list[k & 7]; s = (s + o.a * 3 + o.b) | 0; }
  return s;
}
var out = [];
for (var r = 0; r < 300; r++) {
  var list = [];
  for (var j = 0; j < 8; j++) list.push({ a: j - 3 + r, b: (j * 7) | 0 });
  if (r == 200) list[3].a = 1.5;
  if (r == 250) list[5] = { a: 2, b: 3, c: 4 };
  if (r == 260) list[1].b = -1000000;
  out.push(run(list, 500));
}
print(out.slice(-3).join(",") + " " + out[100] + " " + out[200] + " " + out[250] + " " + out[260]);
    
// expect: 458420,459920,461420 162920 275372 339436 -62597521
