// A sum that reads a hole is NaN: the residual image's presence check fails and the engine prints it.
var n = 4 + (process.argv.length > 2 ? 1 : 0);
var values = [];
for (var i = 0; i < n; i++) values[i] = i * 7;
values[n + 1] = 1;
var total = 0;
for (var i = 0; i <= n; i++) total = total + values[i];
console.log(total);
