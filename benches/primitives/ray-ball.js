// RayTrace, `Sphere.intersect` and `Plane.intersect`: a ray against a ball and a plane, with Vector objects as in the program.
// One round is one ray; two steps per round, one for each shape. The answer is the floor of the sum of the hit distances.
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
  }
};
Vector.add = function (v, w) { return new Vector(w.x + v.x, w.y + v.y, w.z + v.z); };
Vector.subtract = function (v, w) { return new Vector(v.x - w.x, v.y - w.y, v.z - w.z); };
Vector.multiplyScalar = function (v, w) { return new Vector(v.x * w, v.y * w, v.z * w); };
var ball = { position: new Vector(0, 0, -5), radius: 1.5 };
var plane = { position: new Vector(0, -1, 0), d: 1.5 };
function sphereHit(ray) {
  var dst = Vector.subtract(ray.position, ball.position);
  var B = dst.dot(ray.direction);
  var C = dst.dot(dst) - ball.radius * ball.radius;
  var D = B * B - C;
  if (D > 0) return -B - Math.sqrt(D);
  return 0;
}
function planeHit(ray) {
  var Vd = plane.position.dot(ray.direction);
  if (Vd == 0) return 0;
  var t = -(plane.position.dot(ray.position) + plane.d) / Vd;
  return t <= 0 ? 0 : t;
}
function run(rounds) {
  var sum = 0;
  for (var k = 0; k < rounds; k++) {
    var ray = { position: new Vector(0, 0, 0), direction: new Vector((k * 37 % 101) / 50.5 - 1, (k * 53 % 103) / 51.5 - 1, -1).normalize() };
    sum += sphereHit(ray);
    sum += planeHit(ray);
  }
  return Math.floor(sum);
}
console.log(run(+scriptArgs[1]));
