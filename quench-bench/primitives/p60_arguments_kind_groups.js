// OPS_PER_ITER=64
// Primitive: shape() reads its argument count and one parameter's kind, called with 1, 2 and 3 arguments of several
// kinds: a count-1 group of a number and a text, which kinds clash within one count, so the count and the kinds must
// both key each copy. One op = one step(k): five calls summed.
function shape(a) {
  var n = arguments.length;
  return n * 10 + (typeof a === "number" ? 1 : 0);
}
function step(k) {
  return shape(k) + shape("a") + shape(1, "a") + shape(k, 2, 3) + shape(true, k);
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) {
  for (var k = 0; k < 64; k++) total = (total + step(k)) | 0;
}
console.log("p60_arguments_kind_groups " + total);
