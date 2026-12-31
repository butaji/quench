// Rewrite, `rewrite_nboyer`: a term's arguments first, then the rules hanging on its symbol, unified one by one; the rule's
// right side, with the bindings put in, is rewritten again. Symbols are [name, rules] records, atoms strings or numbers.
// 100 rules built from a few numbers at start, 7 symbols with rules, a term of 127 nodes rewritten once per round.
var RULES = 100;
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
var syms = [];
for (var k = 0; k < 8; k++) syms.push(['f' + k, null]);
var unify_subst = null, rewrites = 0;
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
function apply_subst(alist, term) {
  if (!(term instanceof sc_Pair)) {
    var bound = sc_assq(term, alist);
    return bound !== false ? bound.cdr : term;
  }
  return new sc_Pair(term.car, apply_subst_list(alist, term.cdr));
}
function apply_subst_list(alist, l) {
  return l === null ? null : new sc_Pair(apply_subst(alist, l.car), apply_subst_list(alist, l.cdr));
}
function rewrite(term) {
  rewrites++;
  if (!(term instanceof sc_Pair)) return term;
  var t = new sc_Pair(term.car, rewrite_args(term.cdr));
  var lst = term.car[1];
  while (true) {
    if (lst === null) return t;
    unify_subst = null;
    if (one_way_unify1(t, lst.car.car)) return rewrite(apply_subst(unify_subst, lst.car.cdr));
    lst = lst.cdr;
  }
}
function rewrite_args(l) {
  return l === null ? null : new sc_Pair(rewrite(l.car), rewrite_args(l.cdr));
}
// The rules, from numbers: head symbol k, lower symbol j, one of four shapes of the left side, a constant c.
function make_rules() {
  for (var r = 0; r < RULES; r++) {
    var k = 1 + r % 7, j = Math.floor(r / 4) % k, shape = r % 4, c = Math.floor(r / 28) % 3;
    var lhs, rhs;
    var J = syms[j], K = syms[k];
    if (shape === 0) {
      lhs = new sc_Pair(K, new sc_Pair('x', new sc_Pair('y', null)));
      rhs = new sc_Pair(J, new sc_Pair('y', new sc_Pair('x', null)));
    } else if (shape === 1) {
      lhs = new sc_Pair(K, new sc_Pair(new sc_Pair(J, new sc_Pair('x', null)), new sc_Pair('y', null)));
      rhs = new sc_Pair(J, new sc_Pair('x', new sc_Pair('y', null)));
    } else if (shape === 2) {
      lhs = new sc_Pair(K, new sc_Pair('x', new sc_Pair(c, null)));
      rhs = new sc_Pair(J, new sc_Pair('x', new sc_Pair('x', null)));
    } else {
      lhs = new sc_Pair(K, new sc_Pair(new sc_Pair(J, new sc_Pair('x', null)), new sc_Pair(new sc_Pair(J, new sc_Pair('y', null)), null)));
      rhs = new sc_Pair(J, new sc_Pair('y', new sc_Pair('x', null)));
    }
    K[1] = new sc_Pair(new sc_Pair(lhs, rhs), K[1]);
  }
}
// The term: a tree of 127 nodes from numbers, the leaves 0, 1, 2, 'a', 'b'.
var seed = 7;
function next() {
  seed = (seed * 1103 + 12345) % 65536;
  return seed;
}
function build(depth) {
  var r = next();
  if (depth === 0 || r % 3 === 0) return [0, 1, 2, 'a', 'b'][r % 5];
  var s = syms[1 + next() % 7], a = build(depth - 1), b = build(depth - 1);
  return new sc_Pair(s, new sc_Pair(a, new sc_Pair(b, null)));
}
function run(rounds) {
  make_rules();
  var term = build(6), sum = 0;
  for (var i = 0; i < rounds; i++) {
    rewrites = 0;
    rewrite(term);
    sum = (sum + rewrites) % 1000003;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
