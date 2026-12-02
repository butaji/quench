// A read of a name no binding holds, past a check that fails: its ReferenceError leaves the run uncaught.
function f(x) {
  if (x > 3) report("bad");
  return x;
}
const n = +process.argv[process.argv.length - 1];
var s = 0;
for (var i = 0; i < n; i++) s += f(i);
console.log(s);
