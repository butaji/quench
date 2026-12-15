// forms: Specialized
// A `var` read before any write is `undefined`, even when its frame slot moved into a
// register of a reused frame (TOD-140: TypeScript's `(function (E) {...})(E || (E = {}))`).
function junk() { var a = 'j1', b = 'j2', c = 'j3', d = 'j4', e = 'j5', h = 'j6', i = 'j7', k = 'j8', m = 'j9'; return [a, b, c, d, e, h, i, k, m].join(); }
             function g() { var A, B; f(A || (A = 1)); function f(x) { return x; } return [A, B, typeof B].join(); }
             function maybe() { var x; if (junk() === '') x = 1; return typeof x; }
             function assigned() { var y; y = 2; return y; }
             junk(); print(g()); junk(); print(maybe()); print(assigned());
// expect: 1,,undefined
// expect: undefined
// expect: 2
