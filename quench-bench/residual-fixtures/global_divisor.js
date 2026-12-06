// A quotient by a global the program sets once (an integer kind of one value) is an interval, so its floor is an
// int32 index: crypto's Math.floor(n / BI_DB), BI_DB set by setupEngine.
var D;
function setup(b) { D = b; }
function f(n) { return Math.floor(n / D); }
setup(28);
var s = 0;
var n = +process.argv[process.argv.length - 1];
var a = []; for (var i = 0; i < n; i++) { a[f(i & 1023)] = i; s = (s + a.length) | 0; }
console.log("global_divisor", s);
