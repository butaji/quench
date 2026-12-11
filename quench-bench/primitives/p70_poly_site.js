// OPS_PER_ITER=1000000
// Primitive (S6, polymorphic call site, 3 classes): one call site, shapes[j % 3].area(), sees three constructors with
// three different area methods in a fixed rotation. The site's callee fact is a 3-entry table, not a monomorphic guard.
function Sq(s) { this.s = s; }
Sq.prototype.area = function () { return this.s * this.s; };
function Rect(w, h) { this.w = w; this.h = h; }
Rect.prototype.area = function () { return this.w * this.h; };
function Tri(b, h) { this.b = b; this.h = h; }
Tri.prototype.area = function () { return (this.b * this.h) >> 1; };
function sumAreas(shapes, n) {
  var acc = 0;
  for (var j = 0; j < n; j++) acc = (acc + shapes[j % 3].area()) | 0;
  return acc;
}
function runIter() { return sumAreas([new Sq(7), new Rect(4, 9), new Tri(6, 5)], 1000000); }
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p70_poly_site " + sum);
