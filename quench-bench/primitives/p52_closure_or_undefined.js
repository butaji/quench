// OPS_PER_ITER=3000
function inc(x) { return x + 1; }
function pick(k) {
  var f;
  if ((k & 3) == 1) f = inc;
  else if ((k & 3) == 2) f = null;
  return f;
}
function run(k) {
  var f = pick(k), acc = 0;
  if (f != null) acc = f(k);
  if (f === void 0) acc += 7;
  if (f === null) acc += 3;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) for (var k = 0; k < 3000; k++) sum = (sum + run(k + i)) | 0;
console.log("p52_closure_or_undefined " + sum);
