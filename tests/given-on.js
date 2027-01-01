// Functions that take `arguments`, called so often that they are compiled: with every number of arguments, for several classes, and with values that change their form.
function make() { return function () { this.initialize.apply(this, arguments); }; }
var A = make(), B = make(), C = make();
A.prototype = { initialize: function (x, y, z) { this.s = x + y + z; } };
B.prototype = { initialize: function (x) { this.s = arguments.length * 100 + (x === undefined ? 7 : x); } };
C.prototype = { initialize: function (a, b, c, d, e, f) { this.s = [a, b, c, d, e, f].join("-"); } };
var other = { k: 1000, own: function () { return sum.apply(this, arguments); } };
function sum() { var t = this.k || 0; for (var i = 0; i < arguments.length; i++) t += arguments[i]; return t; }
function on() { return sum.apply(other, arguments); }
function changed(a, b) { arguments[0] = 5; return arguments[0] + arguments.length + (b || 0); }
function run(n) {
  var t = 0, last = "";
  for (var i = 0; i < n; i++) {
    t += new A(i, 1, 2).s + new B().s + new B(i % 7).s + new B(1, 2, 3, 4, 5, 6, 7, 8).s;
    last = new C(i, 2, 3, 4, 5, 6).s + new C(i, 2, 3, 4).s;
    t += on() + on(1) + on(1, 2) + on(1, 2, 3) + on(1, 2, 3, 4) + on(1, 2, 3, 4, 5) + other.own(i, 1) + changed(1, 2) + changed(3);
    if (i == n - 9) t += new A(0.5, 0.25, i).s;
  }
  return t + " " + last + " " + new A("a", 1, 2).s + " " + new A(1).s + " " + new B(undefined).s;
}
console.log(run(10));
console.log(run(60000));
