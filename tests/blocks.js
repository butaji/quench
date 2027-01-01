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
