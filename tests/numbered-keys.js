// A text that ends in a number is a name too, but only one that ends so.
(function () {
  function O() { this.a1 = "a"; this.b = "b"; this.isNaN = 0; this.toInfinity = 0; this.length = 3; }
  function put(o, t, n, v) { o[t + n] = v; return o; }
  var o = new O(), t = ["a", "is", "to", "", "b"], n = [1, NaN, Infinity, 7, 2], s = "";
  for (var i = 0; i < 5; i++) put(o, t[i], n[i], new O());
  console.log(typeof o.a1, o.b, typeof o.isNaN, typeof o.toInfinity, o.length, typeof o[7], o.b2.b, o.b3);
  for (i = 0; i < 5; i++) s += typeof o[t[i] + n[i]] + " ";
  console.log(s);
})();
// An array that is written out keeps its items apart until somebody writes to it.
(function () {
  function read(l) { return l[0]() + l[1] + l[2].x; }
  function make(k) { return [function () { return "f"; }, k, { x: k }]; }
  var l = make(4), m = make("t"); console.log(read(l), read(m));
  m[1] = function () { return 1; }; m[2] = { x: null }; console.log(typeof m[1], m[2].x, m.length, m[3]);
})();
// A number finds a method where a text does, and comes along with one.
String.prototype.shown = function () { return "(" + this + ")"; }; Number.prototype.shown = String.prototype.shown;
(function () {
  var last;
  function shown(o) { if (o.shown) return o.shown(); return o.toString(); }
  function go(run) { last = run(); console.log(shown(last)); }
  go(function () { return "abc"; }); go(function () { return 7; }); go(function () { return 7.5; });
})();
