// OPS_PER_ITER=196608
// Primitive: earley-boyer's sc_Pair cons cells whose cars mix kinds: small ints, strings from a fixed table, and nested
// pairs; cdr is a pair or null. Builds lists, walks them with a recursive function that dispatches on typeof and
// instanceof of car, and folds a checksum. Isolates a car register that holds values of different kinds.
// One op = one cons cell visited by the walk (256 cells per list, 768 lists per runIter).
function strOf(i) {
  if (i === 0) return "alpha";
  if (i === 1) return "beta";
  if (i === 2) return "gamma";
  if (i === 3) return "delta";
  if (i === 4) return "epsilon";
  if (i === 5) return "zeta";
  if (i === 6) return "eta";
  return "theta";
}
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function sc_buildMixed(n, seed) {
  var res = null;
  for (var i = 0; i < n; i++) {
    seed = (seed * 69069 + 1) | 0;
    var k = seed & 3;
    if (k === 0) res = new sc_Pair(seed & 1023, res);
    else if (k === 1) res = new sc_Pair(strOf(seed & 7), res);
    else res = new sc_Pair(new sc_Pair(seed & 7, null), res);
  }
  return res;
}
function sc_walk(l, h) {
  if (l === null) return h;
  var car = l.car, v;
  if (typeof car === "number") v = car;
  else if (typeof car === "string") v = car.length * 7 + car.charCodeAt(0);
  else if (car instanceof sc_Pair) v = car.car * 5 + 3;
  else v = 0;
  return sc_walk(l.cdr, (h * 31 + v) | 0);
}
function runIter() {
  var acc = 0;
  for (var r = 0; r < 768; r++) {
    var l = sc_buildMixed(256, r * 7 + 1);
    acc = (acc + sc_walk(l, r)) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p26_cons_mixed_kinds " + sum);
