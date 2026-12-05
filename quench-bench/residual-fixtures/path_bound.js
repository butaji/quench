// Two reads of one access path (`this.a`) in one run hold one bound: the length read of `size()` bounds the element
// read of `at(i)`. A store of the field between them starts a new path, whose read is tested again.
function Box(a) { this.a = a; }
Box.prototype.size = function () { return this.a.length; };
Box.prototype.at = function (i) { return this.a[i]; };
var n = +process.argv[process.argv.length - 1], s = 0;
function empty() { return []; }
var b = new Box(empty()), other = new Box(empty());
for (var k = 0; k < n; k++) { b.a.push(k); if (k < 4) other.a.push(k); }
for (var i = 0; i < b.size(); i++) s = (s + b.at(i)) | 0;
for (var j = 0; j < b.size(); j++) {
  var keep = b.a;
  if (j == 5) b.a = other.a;
  var v = b.at(j);
  s = (s + (v | 0)) | 0;
  b.a = keep;
}
console.log("path_bound", s);
