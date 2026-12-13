// A sized array's stores at fixed indices in mixed forms (a binary64 beside int32s) and a hole: each element is read
// back in the form it was stored, and `undefined + int` of the hole is NaN.
var n = +process.argv[process.argv.length - 1];
var a = new Array(3); a[0] = n; a[2] = 2;
var s = "";
for (var k = 0; k < 3; k++) s += (a[k] + k) + "," + (a[k] * 2) + "," + (a[k] + "x") + "," + (a[k] | 0) + ";";
console.log("mixed_stores " + s);
