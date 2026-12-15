// Rest lists compiled as their function's `arguments` binding (`compile::rest_alias`): each read
// answers as the rest array would, and an escaping, written or captured rest list stays one.
function g() { return Array.prototype.join.call(arguments, '-'); }
function count(...a) { return a.length; }
function at(...a) { return a[1] + ':' + a[5] + ':' + a['0']; }
function spread(...a) { return g(...a); }
function apply(...a) { return g.apply(null, a); }
function kind(...a) { return a.map === undefined; }
print(count() + ',' + count(1, 2, 3));
print(at(1, 2, 3));
print(spread(1, 2, 3) + ',' + spread());
print(apply(4, 5));
print(kind(1));
// expect: 0,3
// expect: 2:undefined:1
// expect: 1-2-3,
// expect: 4-5
// expect: false
