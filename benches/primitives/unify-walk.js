// EarleyBoyer, one_way_unify1 (the unifier) with no rewriting: a pattern and a ground term of equal shape, the pattern's leaves bind or compare.
// One step is one call of one_way_unify1 on a node (a pair or a leaf). Both terms are built once; a match and a miss are unified each round.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
var unify_subst = null, calls = 0, pos = 0;
function sc_assq(o, al) {
  while (al !== null) {
    if (al.car.car === o) return al.car;
    al = al.cdr;
  }
  return false;
}
function is_equal(x, y) {
  if (!(x instanceof sc_Pair)) return x === y;
  if (!(y instanceof sc_Pair) || x.car !== y.car) return false;
  var a = x.cdr, b = y.cdr;
  while (true) {
    if (a === null) return b === null;
    if (b === null || !is_equal(a.car, b.car)) return false;
    a = a.cdr;
    b = b.cdr;
  }
}
function one_way_unify1(term1, term2) {
  calls++;
  if (!(term2 instanceof sc_Pair)) {
    var bound = sc_assq(term2, unify_subst);
    if (bound !== false) return is_equal(term1, bound.cdr);
    if (typeof term2 === 'number') return term1 === term2;
    unify_subst = new sc_Pair(new sc_Pair(term2, term1), unify_subst);
    return true;
  }
  if (!(term1 instanceof sc_Pair) || term1.car !== term2.car) return false;
  var l1 = term1.cdr, l2 = term2.cdr;
  while (true) {
    if (l1 === null) return l2 === null;
    if (l2 === null || !one_way_unify1(l1.car, l2.car)) return false;
    l1 = l1.cdr;
    l2 = l2.cdr;
  }
}
// mode 0: the pattern (variables 'v0'..'v7' at the leaves that are not multiples of 3, numbers at the others);
// mode 1: the ground term that matches it; mode 2: the same, one constant leaf from position 1000 on differs.
function build(depth, mode) {
  var p = pos++;
  if (depth === 0) {
    if (p % 3 === 0) {
      var c = (p * 7) % 10;
      if (mode === 2 && p >= 1000) c += 1;
      return c;
    }
    return mode === 0 ? 'v' + (p * 5) % 8 : (p * 5) % 8;
  }
  var sym = 'f' + depth % 3;
  var a = build(depth - 1, mode), b = build(depth - 1, mode);
  return new sc_Pair(sym, new sc_Pair(a, new sc_Pair(b, null)));
}
function run(rounds) {
  pos = 0;
  var pat = build(10, 0);
  pos = 0;
  var gnd = build(10, 1);
  pos = 0;
  var miss = build(10, 2);
  var sum = 0, hits = 0, binds = 0;
  for (var r = 0; r < rounds; r++) {
    unify_subst = null;
    calls = 0;
    if (one_way_unify1(gnd, pat)) hits++;
    for (var s = unify_subst; s !== null; s = s.cdr) binds++;
    sum = (sum + calls) % 1000003;
    unify_subst = null;
    calls = 0;
    if (one_way_unify1(miss, pat)) hits++;
    sum = (sum + calls) % 1000003;
  }
  return (sum * 3 + hits * 5 + binds) % 1000003;
}
console.log(run(+scriptArgs[1]));
