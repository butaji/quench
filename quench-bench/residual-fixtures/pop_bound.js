// A stack that pops elsewhere: a loop bounded by its own length reads in bounds.
function P(v) { this.v = v; }
function sum(a) { var s = 0; for (var i = 0; i < a.length; i++) s = (s + a[i].v) | 0; return s; }
var n = +process.argv[process.argv.length - 1], a = [], t = 0;
for (var k = 0; k < 64; k++) a.push(new P(k));
for (var r = 0; r < n; r++) { a.pop(); a.push(new P(r & 63)); t = (t + sum(a)) | 0; }
console.log("pop_bound", t);
