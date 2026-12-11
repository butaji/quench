// OPS_PER_ITER=1000000
// Primitive (S17, accessor on the hot path): Vec defines x as a getter/setter pair and sum as a getter on the
// prototype. Each step writes v.x (the setter runs) and reads v.sum and v.x (two getters run). Every accessor call is
// a call site, so this should behave like the S6/S7 sites rather than like a plain field load.
function Vec(x, y) { this._x = x; this._y = y; }
Object.defineProperty(Vec.prototype, "sum", { get: function () { return (this._x + this._y) | 0; } });
Object.defineProperty(Vec.prototype, "x", {
  get: function () { return this._x; },
  set: function (v) { this._x = (v * 3) | 0; }
});
function runIter() {
  var v = new Vec(1, 2);
  var acc = 0;
  for (var j = 0; j < 1000000; j++) {
    v.x = j;
    acc = (acc + v.sum + v.x) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p80_accessor_site " + sum);
