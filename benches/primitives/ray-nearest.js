// RayTrace, Engine.testIntersection: heterogeneous shape dispatch and nearest-hit reduction.
function dot(ax, ay, az, bx, by, bz) { return ax*bx + ay*by + az*bz; }
function intersect(kind, px, py, pz, radius, offset, ox, oy, oz, dx, dy, dz) {
  if (kind === 1) {
    var vd = dot(px, py, pz, dx, dy, dz);
    if (vd === 0) return -1;
    var t = -(dot(px, py, pz, ox, oy, oz) + offset) / vd;
    return t > 0 ? t : -1;
  }
  var x = ox-px, y = oy-py, z = oz-pz;
  var b = dot(x, y, z, dx, dy, dz);
  var disc = b*b - (x*x + y*y + z*z - radius*radius);
  return disc > 0 ? -b-Math.sqrt(disc) : -1;
}
var normalLength = Math.sqrt(1.07);
function run(rounds) {
var total = 0;
for (var k = 0; k < rounds; k++) {
  var dx = (k*37%101)/50.5-1, dy = (k*53%103)/51.5-1, dz = 5;
  var m = Math.sqrt(dx*dx + dy*dy + dz*dz);
  dx /= m; dy /= m; dz /= m;
  var best = 2000, hits = 0, bestIndex = -1;
  for (var i = 0; i < 3; i++) {
    var kind = i === 0 ? 1 : 0;
    var px = i === 0 ? 0.1/normalLength : (i === 1 ? -1.5 : 1);
    var py = i === 0 ? 0.9/normalLength : (i === 1 ? 1.5 : 0.25);
    var pz = i === 0 ? -0.5/normalLength : (i === 1 ? 2 : 1);
    var radius = i === 1 ? 1.5 : 0.5, offset = 1.2;
    var info = intersect(kind, px, py, pz, radius, offset, 0, 0, -15, dx, dy, dz);
    if (info >= 0 && info < best) { best = info; bestIndex = i; hits++; }
  }
  total += (best < 2000 ? best : 0) * 100 + hits + (bestIndex + 1) * 0.25;
}
return Math.floor(total);
}
console.log(run(+scriptArgs[1]));
