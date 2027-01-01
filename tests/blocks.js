// What is thrown, what a protected block gives, `call` and `apply`, the object `arguments`, and library methods on values of several kinds.
function Cell(a, d) { this.car = a; this.cdr = d; }
function fails(x) { throw new Cell(x, null); }
function tried(f, x) { try { return f(x); } catch (e) { return e instanceof Cell ? e.car : "other"; } finally { count++; } }
var count = 0;
function given() { var a = arguments; return a; }
function sum() { var n = 0; for (var i = 0; i < arguments.length; i++) n += arguments[i].car; return n; }
function area(k) { return this.car * k; }
function text(o) { return o.toString(); }
var cells = [new Cell(1, null), new Cell(2, null), new Cell(3, null)];
var n = 0, kinds = [12, "text", cells, new Cell(5, null), function () {}];
for (var i = 0; i < 300; i++) {
  n += tried(fails, i) + tried(function (x) { return x * 2; }, i);
  n += sum.apply(null, cells) + sum.apply(null, given(cells[0], cells[2])) + area.call(cells[i % 3], 2);
  n += cells.concat(cells[1]).slice(1)[2].car + cells.slice(0).reverse()[0].car;
}
console.log(n, count, tried(function () { return null.x; }), text(kinds[0]), text(kinds[1]), text(kinds[3]));
given(cells[0], 7)[0].car = 9;
console.log(cells[0].car, given(cells[0], 7)[0].car, sum.call(null, cells[0], cells[1]), given(1, 2).length);
try { try { throw cells[2]; } finally { count = 0; } } catch (e) { e.car += 1; }
console.log(cells[2].car, count);
// `arguments` as an object: put into other objects, written, asked by name and by a function inside.
function made() { var r = null, a = arguments; for (var i = a.length - 1; i >= 0; i--) r = new Cell(a[i], r); return r; }
function sent() { var a = arguments; a[1] = new Cell(8, null); a[5] = 7; a.name = "n"; return [a.length, a[1].car, a[5], a[2], a.name, a[9]]; }
function named(x, y) { var a = arguments; return [x, y, a.length, a[0], a[2]].join("/"); }
function kept(f) { var a = arguments; return function (k) { return f(a[k]); }; }
var t = 0;
for (var i = 0; i < 4000; i++) { var p = made(new Cell(i % 7, null), new Cell(2, p), new Cell(3, null)); t += p.car.car + p.cdr.car.car + p.cdr.cdr.car.car; p = null; }
console.log(t, made() === null, made(1, "b").cdr.car, sent(1).join(), sent(1, 2, 3).join());
console.log(named(), named(1), named(1, 2, 3), kept(function (x) { return x ? x.car : "none"; }, new Cell(4, null))(1), kept(function (x) { return x ? 1 : "none"; })(3));
