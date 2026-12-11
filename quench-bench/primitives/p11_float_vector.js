// OPS_PER_ITER=1100000
// Primitive: raytrace.js Flog.RayTracer.Vector (add, subtract, multiplyScalar, dot, magnitude, normalize) in a
// ray-sphere intersection loop (Sphere.intersect shape). Each method returns a NEW Vector.
// One op = one Vector method call (normalize counts its inner magnitude call); 11 per ray, 100000 rays.
function Vector(x, y, z) { this.x = x; this.y = y; this.z = z; }
Vector.prototype.add = function (w) { return new Vector(this.x + w.x, this.y + w.y, this.z + w.z); };
Vector.prototype.subtract = function (w) { return new Vector(this.x - w.x, this.y - w.y, this.z - w.z); };
Vector.prototype.multiplyScalar = function (w) { return new Vector(this.x * w, this.y * w, this.z * w); };
Vector.prototype.dot = function (w) { return this.x * w.x + this.y * w.y + this.z * w.z; };
Vector.prototype.magnitude = function () {
  return Math.sqrt((this.x * this.x) + (this.y * this.y) + (this.z * this.z));
};
Vector.prototype.normalize = function () {
  var m = this.magnitude();
  return new Vector(this.x / m, this.y / m, this.z / m);
};
var RAYS = 100000;
var SPHERE_R2 = 1.5 * 1.5;
function runIter() {
  var o = new Vector(0, 0, -5), c = new Vector(0.25, -0.25, 2.0), light = new Vector(0.4, 0.6, -0.7);
  var acc = 0;
  for (var j = 0; j < RAYS; j++) {
    var ux = ((j & 255) - 128) / 256, uy = (((j >> 8) & 255) - 128) / 256;
    var dir = new Vector(ux, uy, 1).normalize();
    var dst = o.subtract(c);
    var b = dst.dot(dir);
    var cc = dst.dot(dst) - SPHERE_R2;
    var D = b * b - cc;
    var disc = D > 0 ? Math.sqrt(D) : 0;
    var t = -b - disc;
    var p = o.add(dir.multiplyScalar(t));
    var nrm = p.subtract(c).normalize();
    var lam = nrm.dot(light);
    acc += lam > 0 ? lam : 0;
  }
  return (acc * 1000) | 0;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p11_float_vector " + sum);
