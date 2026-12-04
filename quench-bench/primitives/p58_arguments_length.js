// OPS_PER_ITER=64
// Primitive: list() builds a cons list of its arguments by arguments.length and arguments[i] (earley-boyer's sc_list),
// called with 0, 1, 2 and 3 arguments, so each count is a fact of the call site's own copy of list. One op = one step(k):
// four lists built and summed.
function Pair(car, cdr) { this.car = car; this.cdr = cdr; }
function list() {
  var r = null;
  for (var i = arguments.length - 1; i >= 0; i--) r = new Pair(arguments[i], r);
  return r;
}
function sum(l) {
  var s = 0;
  while (l !== null) { s = (s + l.car) | 0; l = l.cdr; }
  return s;
}
function step(k) {
  var a = k & 7, b = (k >> 3) & 7;
  return sum(list()) + sum(list(a)) + sum(list(a, b)) + sum(list(a, b, k));
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) {
  for (var k = 0; k < 64; k++) total = (total + step(k)) | 0;
}
console.log("p58_arguments_length " + total);
