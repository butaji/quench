// More functions than a row can name: the last ones are interpreted, and nothing is kept of them that isn't there.
var n = 0, kept = [];
for (var i = 0; i < 700; i++) {
  var t = "var a = [];";
  for (var k = 0; k < 100; k++) t += "a.push(function (x) { return x + " + k + " });";
  var a = (0, eval)(t + "a");
  for (k = 0; k < 100; k++) n += a[k](1);
  if (i % 100 == 0) kept.push(a);
}
function hot(x) { var s = 0; for (var j = 0; j < 500; j++) s += x % 7; return s }
for (i = 0; i < 2000; i++) n += hot(i);
for (i = 0; i < 300; i++) kept.push(new Array(20000).fill(i));
for (i = 0; i < 2000; i++) n += kept[i % 7][i % 100](1);
console.log(n, kept.length);
