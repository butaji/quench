// Element reads that step with a loop counter (`loop_step`): a counter from a negative start, keys past either end
// of the array (`undefined`), a union of two grown arrays from different sites, and an early exit from a loop over one.
function Box() { this.values = new Array(); }
Box.prototype.add = function (value) { this.values.push(value); };
Box.prototype.sum = function (from, to) {
  var total = 0;
  for (var i = from; i < to; i++) {
    var v = this.values[i];
    total = (total + (v ? v : 100)) | 0;
  }
  return total;
};
Box.prototype.firstAbove = function (limit) {
  for (var i = 0; i < this.values.length; i++) {
    if (this.values[i] > limit) return i;
  }
  return -1;
};
function small(count) {
  var box = new Box();
  for (var i = 0; i < count; i++) box.add(i + 1);
  return box;
}
function large(count) {
  var box = new Box();
  for (var i = 0; i < count; i++) box.add((i + 1) * 10);
  return box;
}
var n = +process.argv[process.argv.length - 1];
var s = 0;
for (var round = 0; round < n; round++) {
  var box = round & 1 ? small(n + 8) : large(n + 8);
  s = (s + box.sum(-3, 11)) | 0;
  s = (s + box.firstAbove(round)) | 0;
}
var pick = n & 1 ? small(n + 8) : large(n + 8);
console.log("loop_step " + s + " " + pick.sum(-2, 10) + " " + pick.sum(n + 5, n + 9));
