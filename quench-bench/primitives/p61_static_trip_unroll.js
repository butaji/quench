// OPS_PER_ITER=64
// Primitive: an sc_list-shaped build reads its arguments by index in a counted loop, called with several counts and a
// different kind at each position (a number, a text, an object, null). Each count's copy has a static trip count, so
// the loop unrolls and each a[i] has a static index and an exact kind: its term is static there. The walk counts cells.
function Pair(head, tail) { this.head = head; this.tail = tail; }
function build() {
  var res = null;
  var acc = 0;
  var a = arguments;
  for (var i = a.length - 1; i >= 0; i--) {
    var h = a[i];
    var t = typeof h === "number" ? h * h : typeof h === "string" ? 4 : h === null ? 5 : h.v;
    acc = (acc + t) | 0;
    res = new Pair(h, res);
  }
  return new Pair(acc, res);
}
function sum(list) {
  var n = 0;
  var cells = list.tail;
  while (cells !== null) { n = n + 1; cells = cells.tail; }
  return list.head + n * 100;
}
function step(k) {
  return sum(build(k, "ab", { v: 7 }, null)) + sum(build(k, 1, "xyz")) + sum(build(k, "q", { v: 2 }, null, k, 3));
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) {
  for (var k = 0; k < 64; k++) total = (total + step(k)) | 0;
}
console.log("p61_static_trip_unroll " + total);
