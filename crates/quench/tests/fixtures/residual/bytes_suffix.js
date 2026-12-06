// substr of a Number's radix text from a Static start (bnpToRadix's digit groups), and a start past its end.
var n = (process.argv.length & 1) + 2;
var r = "";
for (var i = 0; i < 4; i++) r = (256 + i * 37 * n).toString(16).substr(1) + r;
console.log(r, "[" + (5 * n).toString(10).substr(4) + "]");
