// RayTrace: vectors that live for one expression, made by a constructor and used by methods.
function Vector(x, y, z) {
  this.x = x;
  this.y = y;
  this.z = z;
}
Vector.prototype = {
  dot: function (o) { return this.x * o.x + this.y * o.y + this.z * o.z; }
};
Vector.add = function (a, b) { return new Vector(a.x + b.x, a.y + b.y, a.z + b.z); };
Vector.scale = function (a, k) { return new Vector(a.x * k, a.y * k, a.z * k); };
function run(rounds) {
  var p = new Vector(0.5, 1.5, 2.5), v = new Vector(0.1, 0.2, 0.3), sum = 0;
  for (var i = 0; i < rounds; i++) {
    p = Vector.scale(Vector.add(p, v), 0.999);
    sum += p.dot(v);
  }
  return sum;
}
console.log(Math.floor(run(+scriptArgs[1])));
