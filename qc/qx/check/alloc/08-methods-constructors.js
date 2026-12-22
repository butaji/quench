// => n 5 5\n7 30 true\nundefined 9
var counter = { n: 0, inc: function (by) { this.n = this.n + by; return this; }, get: function () { return this.n; } };
counter.inc(2).inc(3); print("n", counter.get(), counter.n);
function Point(x, y) { this.x = x; this.y = y; }
Point.prototype.sum = function () { return this.x + this.y; };
var p = new Point(3, 4), q = new Point(10, 20); print(p.sum(), q.sum(), p.sum === q.sum);
function Box(v) { this.v = v; } Box.prototype.v = 0; print(new Box().v, new Box(9).v);
