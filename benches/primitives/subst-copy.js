// EarleyBoyer, apply_subst: a term of pairs with variables and numbers at its leaves is copied with three bindings put in, once per round,
// so each round makes a new short-lived term. One step is one call of apply_subst, on a node or a leaf.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
var visits = 0, made = 0, subs = 0;
function sc_assq(o, al) {
  while (al !== null) {
    if (al.car.car === o) return al.car;
    al = al.cdr;
  }
  return false;
}
function apply_subst(alist, term) {
  visits++;
  if (!(term instanceof sc_Pair)) {
    var bound = sc_assq(term, alist);
    if (bound !== false) {
      subs++;
      return bound.cdr;
    }
    return term;
  }
  made++;
  return new sc_Pair(term.car, apply_subst_list(alist, term.cdr));
}
function apply_subst_list(alist, l) {
  if (l === null) return null;
  made++;
  return new sc_Pair(apply_subst(alist, l.car), apply_subst_list(alist, l.cdr));
}
var seed = 5;
function next() {
  seed = (seed * 1103 + 12345) % 65536;
  return seed;
}
var LEAVES = ['x0', 'x1', 'x2', 'x3', 4, 7, 'a'];
function build(depth) {
  var r = next() >> 4;
  if (depth === 0 || (depth < 8 && r % 4 === 0)) return LEAVES[r % 7];
  var a = build(depth - 1), b = build(depth - 1);
  return new sc_Pair('f' + (r % 3), new sc_Pair(a, new sc_Pair(b, null)));
}
function run(rounds) {
  var term = build(8), sum = 0;
  for (var r = 0; r < rounds; r++) {
    var alist = new sc_Pair(new sc_Pair('x0', r % 17),
      new sc_Pair(new sc_Pair('x1', 'a'), new sc_Pair(new sc_Pair('x2', 9), null)));
    visits = 0;
    made = 0;
    subs = 0;
    apply_subst(alist, term);
    sum = (sum + visits * 3 + made + subs * 5) % 1000003;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
