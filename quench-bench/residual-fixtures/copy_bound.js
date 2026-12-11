// A bound proven on a register copy (`var c = o.n; if (c < 4) o.a[c]`): the comparison reads the copy's
// source, so the index read through the copy is bounded into the literal too.
function Box() { var z = 0; this.n = 0; this.a = [z, z, z, z]; }
Box.prototype.step = function () {
  var c = this.n;
  if (c < 4) { this.a[c] = c + 5; this.n = c + 1; return this.a[c]; }
  this.n = 0;
  return 0;
};
var n = +process.argv[process.argv.length - 1], s = 0;
for (var round = 0; round < n; round++) {
  var b = new Box();
  s = b.step() + b.step() + b.step() + b.step() + b.step();
}
console.log("copy_bound " + s);
