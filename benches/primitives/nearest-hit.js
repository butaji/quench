// RayTrace testIntersection: one ray tested against a scene of four spheres and a plane, each intersect making a new info object.
// One step is one shape's intersect call and its nearest-hit comparison; five steps per round, one ray per round.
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
Vector.subtract = function (v, w) { return new Vector(v.x - w.x, v.y - w.y, v.z - w.z); };
function Info() {
  this.isHit = false;
  this.distance = 0;
  this.shape = null;
}
function Sphere(center, radius) {
  this.center = center;
  this.radius = radius;
}
Sphere.prototype.intersect = function (ray) {
  var info = new Info();
  info.shape = this;
  var dst = Vector.subtract(ray.position, this.center);
  var B = dst.dot(ray.direction);
  var C = dst.dot(dst) - this.radius * this.radius;
  var D = B * B - C;
  if (D > 0) {
    info.isHit = true;
    info.distance = -B - Math.sqrt(D);
  }
  return info;
};
function Plane(normal, d) {
  this.normal = normal;
  this.d = d;
}
Plane.prototype.intersect = function (ray) {
  var info = new Info();
  info.shape = this;
  var Vd = this.normal.dot(ray.direction);
  if (Vd != 0) {
    var t = -(this.normal.dot(ray.position) + this.d) / Vd;
    if (t > 0) {
      info.isHit = true;
      info.distance = t;
    }
  }
  return info;
};
var shapes = [
  new Sphere(new Vector(0, 0, -5), 1.5),
  new Sphere(new Vector(2, 0.5, -6), 1),
  new Sphere(new Vector(-2, -0.5, -4), 0.75),
  new Sphere(new Vector(0.5, 1.5, -9), 2),
  new Plane(new Vector(0, -1, 0), 1.5)
];
function testIntersection(ray) {
  var hits = 0;
  var best = new Info();
  best.distance = 2000;
  for (var i = 0; i < shapes.length; i++) {
    var info = shapes[i].intersect(ray);
    if (info.isHit && info.distance >= 0 && info.distance < best.distance) {
      best = info;
      hits++;
    }
  }
  best.hitCount = hits;
  return best;
}
function run(rounds) {
  var sum = 0, hits = 0;
  for (var k = 0; k < rounds; k++) {
    var ray = {
      position: new Vector(0, 0, 0),
      direction: new Vector((k * 37 % 101) / 50.5 - 1, (k * 53 % 103) / 51.5 - 1, -1).normalize()
    };
    var best = testIntersection(ray);
    if (best.shape != null) sum += best.distance;
    hits += best.hitCount;
  }
  return Math.floor(sum * 1000) + hits;
}
console.log(run(+scriptArgs[1]));
