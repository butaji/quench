// => 1 2 1 3\n15 0
function counter() { var n = 0; return function () { n++; return n; }; }
var c1 = counter(); var c2 = counter(); print(c1(), c1(), c2(), c1());
function adder(k) { return function (v) { return v + k; }; } print(adder(10)(5), adder(-1)(1));
