// A capture stored as an int32 and read back through its Number slot, and a `var` compared before its first store.
var FP, FV, F1;
var extra = process.argv.length > 2 ? 1 : 0;
function setup() { FP = 52 + extra; FV = Math.pow(2, FP); F1 = FP - 28; }
setup();
console.log(FV, F1);
function Field() {
  function sum(x) { var s = 0; for (var i = 1; i <= width; i++) s += x[i]; return s; }
  var width; var size;
  this.resize = function (w) { if (w != width) { width = w; size = (w + 2) * 2; return true; } return false; };
  this.run = function () { var x = new Array(size); for (var i = 0; i < size; i++) x[i] = i; return sum(x); };
  this.resize(64 + extra);
}
console.log(new Field().run());
