// OPS_PER_ITER=998400
// Primitive: earley-boyer's sc_Pair cons cells: sc_cons list construction, then recursive sc_length,
// sc_reverse, sc_append and sc_map over them, and a recursive checksum walk over the mapped values.
// One op = one cons cell allocated or visited by a helper (13 per element per round, 128 elements, 600 rounds).
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function sc_cons(car, cdr) {
  return new sc_Pair(car, cdr);
}
function sc_buildRange(n, init) {
  var res = null;
  for (var i = 0; i < n; i++) res = sc_cons(i + init, res);
  return res;
}
function sc_lengthRec(l) {
  return l === null ? 0 : 1 + sc_lengthRec(l.cdr);
}
function sc_reverseRec(l, acc) {
  return l === null ? acc : sc_reverseRec(l.cdr, sc_cons(l.car, acc));
}
function sc_appendRec(l1, l2) {
  return l1 === null ? l2 : sc_cons(l1.car, sc_appendRec(l1.cdr, l2));
}
function sc_mapRec(proc, l) {
  return l === null ? null : sc_cons(proc(l.car), sc_mapRec(proc, l.cdr));
}
function sc_checksumRec(l, h) {
  return l === null ? h : sc_checksumRec(l.cdr, (h * 31 + l.car) | 0);
}
function sc_salt(x) {
  return (x * 3 + 1) | 0;
}
function runIter() {
  var acc = 0;
  for (var r = 0; r < 600; r++) {
    var l = sc_buildRange(128, r);
    var rev = sc_reverseRec(l, null);
    var app = sc_appendRec(l, rev);
    var mapped = sc_mapRec(sc_salt, app);
    acc = (acc + sc_checksumRec(mapped, sc_lengthRec(mapped))) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p13_cons_list " + sum);
