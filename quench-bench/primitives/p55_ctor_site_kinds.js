// OPS_PER_ITER=4800
// Primitive: one builder makes sc_Pair cells at 60 construction sites whose cars are numbers, strings, null and pairs,
// so the constructor's car parameter joins to Top over its callers and its field store (SetThisField, register 0)
// declines past the copies a callee takes per site. Cars are never read here: a read of the mixed field declines first.
// One op = one cell walked (48 cells per list, 100 lists per runIter).
function sc_Pair(car, cdr) { this.car = car; this.cdr = cdr; }
function build(s) {
  var l = null;
  l = new sc_Pair(s + 0, l); l = new sc_Pair("w0", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 1, null), l); l = new sc_Pair(s + 1, l); l = new sc_Pair("w1", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 2, null), l);
  l = new sc_Pair(s + 2, l); l = new sc_Pair("w2", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 3, null), l); l = new sc_Pair(s + 3, l); l = new sc_Pair("w3", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 4, null), l);
  l = new sc_Pair(s + 4, l); l = new sc_Pair("w4", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 5, null), l); l = new sc_Pair(s + 5, l); l = new sc_Pair("w5", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 6, null), l);
  l = new sc_Pair(s + 6, l); l = new sc_Pair("w6", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 7, null), l); l = new sc_Pair(s + 7, l); l = new sc_Pair("w7", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 8, null), l);
  l = new sc_Pair(s + 8, l); l = new sc_Pair("w8", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 9, null), l); l = new sc_Pair(s + 9, l); l = new sc_Pair("w9", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 10, null), l);
  l = new sc_Pair(s + 10, l); l = new sc_Pair("w10", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 11, null), l); l = new sc_Pair(s + 11, l); l = new sc_Pair("w11", l); l = new sc_Pair(null, l); l = new sc_Pair(new sc_Pair(s & 12, null), l);
  return l;
}
function count(l) {
  var n = 0;
  while (l !== null) { n++; l = l.cdr; }
  return n;
}
function runIter() {
  var acc = 0;
  for (var r = 0; r < 100; r++) acc = (acc * 31 + count(build(r * 7 + 1))) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p55_ctor_site_kinds " + sum);
