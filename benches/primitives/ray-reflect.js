// RayTrace getReflectionRay with the Vector methods it uses (dot, multiplyScalar, add) and normalize, subtract over Math.sqrt.
// One step is one of: normalize the incoming direction, normalize the normal, getReflectionRay, subtract; four steps per round.
function Vector(x, y, z) {
  this.x = x;
  this.y = y;
  this.z = z;
}
Vector.prototype = {
  dot: function (w) { return this.x * w.x + this.y * w.y + this.z * w.z; },
  normalize: function () {
    var m = Math.sqrt(this.x * this.x + this.y * this.y + this.z * this.z);
    return new Vector(this.x / m, this.y / m, this.z / m);
  },
  multiplyScalar: function (f) { return new Vector(this.x * f, this.y * f, this.z * f); },
  add: function (w) { return new Vector(this.x + w.x, this.y + w.y, this.z + w.z); },
  subtract: function (w) { return new Vector(this.x - w.x, this.y - w.y, this.z - w.z); }
};
function Ray(position, direction) {
  this.position = position;
  this.direction = direction;
}
function getReflectionRay(P, N, V) {
  var c1 = -N.dot(V);
  var R1 = N.multiplyScalar(2 * c1).add(V);
  return new Ray(P, R1);
}
var origin = new Vector(0.25, 0.5, 0);
function run(rounds) {
  var sum = 0;
  for (var k = 0; k < rounds; k++) {
    var V = new Vector((k * 37 % 101) / 50.5 - 1, (k * 53 % 103) / 51.5 - 1, -1).normalize();
    var N = new Vector((k * 29 % 97) / 48.5 - 1, (k * 31 % 89) / 44.5 - 1, 0.5 + k % 3).normalize();
    var R = getReflectionRay(origin, N, V);
    var D = R.direction.subtract(V);
    sum += D.dot(N);
  }
  return Math.floor(sum * 1000);
}
console.log(run(+scriptArgs[1]));
