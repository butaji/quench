// Objects passed into a construction live in the frame inside it (frame_objects holders); an identity test and a
// method call on a union of classes keep them, and a holder whose field reaches a heap array lets them out.
function V(x, y) { this.x = x; this.y = y; }
function R(p, d) { this.p = p; this.d = d; }
function Sphere(r) { this.r = r; }
Sphere.prototype.hit = function (ray) { return ray.p.x * this.r + ray.d.y; };
function Plane(k) { this.k = k; }
Plane.prototype.hit = function (ray) { return ray.d.x - this.k * ray.p.y; };
var shapes = [new Sphere(2), new Plane(3)];
var kept = [];
function trace(i, skip) {
  var ray = new R(new V(i, 1), new V(1, i));
  var s = 0;
  for (var k = 0; k < shapes.length; k++) if (shapes[k] != skip) s += shapes[k].hit(ray);
  return s;
}
function leak(i) {
  var ray = new R(new V(i, 2), new V(2, i));
  kept.push(ray.p);
  return ray.d.x;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum += trace(i, i % 3 === 0 ? shapes[0] : null) + leak(i);
var tail = 0;
for (var j = 0; j < kept.length; j++) tail += kept[j].x * kept[j].y;
console.log("nested_holder " + sum + " " + tail);
