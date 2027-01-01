// One class made at many places, lists built before the start, and functions that read `arguments`.
function Cell(a, d) { this.car = a; this.cdr = d; }
function Other(a) { this.only = a; }
Cell.prototype.sum = function () { var n = 0, c = this; while (c instanceof Cell) { n += c.car; c = c.cdr; } return n; };
var data = null;
data = new Cell(0, data);
data = new Cell(1, data);
data = new Cell(2, data);
data = new Cell(3, data);
data = new Cell(4, data);
data = new Cell(5, data);
data = new Cell(6, data);
data = new Cell(7, data);
data = new Cell(8, data);
data = new Cell(9, data);
data = new Cell(10, data);
data = new Cell(11, data);
data = new Cell(12, data);
data = new Cell(13, data);
data = new Cell(14, data);
data = new Cell(15, data);
data = new Cell(16, data);
data = new Cell(2, data);
data = new Cell(18, data);
data = new Cell(19, data);
data = new Cell(20, data);
data = new Cell(21, data);
data = new Cell(22, data);
data = new Cell(23, data);
data = new Cell(24, data);
data = new Cell(25, data);
data = new Cell(26, data);
data = new Cell(27, data);
data = new Cell(28, data);
data = new Cell(29, data);
data = new Cell(30, data);
data = new Cell(31, data);
data = new Cell(32, data);
data = new Cell(33, data);
data = new Cell(34, data);
data = new Cell(35, data);
data = new Cell(36, data);
data = new Cell(37, data);
data = new Cell(38, data);
data = new Cell(39, data);
// Names under which nothing but null ever stands have a place as well.
function emptied(c) { c.red = null; c.green = null; c.blue = null; c.north = null; c.south = null; c.east = null; c.west = null; c.upper = null; c.lower = null; c.inner = null; c.outer = null; c.early = null; c.late = null; return c; }
function list() { var r = null; for (var i = arguments.length - 1; i >= 0; i--) r = new Cell(arguments[i], r); return r; }
function first() { return arguments[0]; }
function work(n) {
  var total = 0;
  for (var i = 0; i < n; i++) {
    total += new Cell(i % 2, data).sum();
    total += new Cell(i % 3, null).sum();
    total += new Cell(i % 4, null).sum();
    total += new Cell(i % 5, data).sum();
    total += new Cell(i % 6, null).sum();
    total += new Cell(i % 7, null).sum();
    total += new Cell(i % 8, data).sum();
    total += new Cell(i % 9, null).sum();
    total += new Cell(i % 10, null).sum();
    total += new Cell(i % 11, data).sum();
    total += new Cell(i % 12, null).sum();
    total += new Cell(i % 13, null).sum();
    total += new Cell(i % 14, data).sum();
    total += new Cell(i % 15, null).sum();
    total += new Cell(i % 16, null).sum();
    total += new Cell(i % 17, data).sum();
    total += new Cell(i % 18, null).sum();
    total += new Cell(i % 19, null).sum();
    total += new Cell(i % 20, data).sum();
    total += new Cell(i % 21, null).sum();
    total += list(1, 2, i % 7).sum() + first(i % 3, data);
    total += emptied(i % 2 ? data : new Cell(i, data)).sum();
    data.car = i % 5;
  }
  return total;
}
console.log(data.sum());
console.log(work(3000));
console.log(data.sum());
console.log(list(new Other(4), 'x').car.only, list(new Other(4), 'x').cdr.car, first('text'), first());

