// A Number-or-undefined value (a growing array's hole) steps and converts as ToNumeric does: undefined + 1 is NaN.
var n = +process.argv[process.argv.length - 1];
var a = [];
for (var i = 0; i < n; i++) if ((i & 1) === 0) a[i] = i;
var nan = 0, sum = 0;
for (var j = 0; j < n; j++) {
  var v = a[j];
  var w = v++;
  if (v !== v) nan++; else sum = (sum + v + w) | 0;
}
console.log("optional_update", nan, sum);
