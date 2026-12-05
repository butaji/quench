// A length bound holds to its array: `i < a.length` proves nothing of `b[i]`, another array of the same literal site.
function mk(n) { var a = []; for (var i = 0; i < n; i++) a.push(i + 1); return a; }
var n = +process.argv[process.argv.length - 1];
var a = mk(n), b = mk(3), s = 0;
for (var i = 0; i < a.length; i++) { s = (s + (b[i] | 0)) | 0; }
console.log("bound_identity", s);
