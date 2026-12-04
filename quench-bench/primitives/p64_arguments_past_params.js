// OPS_PER_ITER=15000
// Primitive: sc_list reads its arguments through `arguments` and conses them in a loop, with a captured constructor, and
// this call site passes 15 object arguments. The arguments past the function's declared parameters (none) were written
// over its locals and capture homes in the analysis, so the constructor read as the last argument's kind and the
// construction declined.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function sc_list() {
  var res = null;
  var a = arguments;
  for (var i = a.length - 1; i >= 0; i--) res = new sc_Pair(a[i], res);
  return res;
}
function p(v) { return new sc_Pair(v, null); }
function runIter() {
  var acc = 0;
  for (var j = 0; j < 1000; j++) {
    var l = sc_list(p(j), p(j + 1), p(j + 2), p(j + 3), p(j + 4), p(j + 5), p(j + 6), p(j + 7), p(j + 8), p(j + 9),
      p(j + 10), p(j + 11), p(j + 12), p(j + 13), p(j + 14));
    for (var c = l; c !== null; c = c.cdr) acc = (acc + c.car.car) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p64_arguments_past_params " + sum);
