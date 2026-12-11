// OPS_PER_ITER=64
// Primitive: wrap() builds a Pair of its argument and reads it back as a number, and Pair is a once-assigned captured
// constructor, so wrap reads it as a static capture and can run as a copy. wrap is called with a number, a number + 1
// and a text, so its parameter clashes and the call sites take copies by kind. One op = one step(k): four pairs built.
function Pair(car, cdr) { this.car = car; this.cdr = cdr; }
function wrap(x) {
  var p = new Pair(x, null);
  return typeof p.car === "number" ? p.car : 0;
}
function step(k) {
  var a = k & 7;
  return wrap(a) + wrap(a + 1) + wrap("x") + wrap(k);
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) {
  for (var k = 0; k < 64; k++) total = (total + step(k)) | 0;
}
console.log("p59_static_capture_copy " + total);
