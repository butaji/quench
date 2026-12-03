// OPS_PER_ITER=600000
// Primitive: short-lived small-object churn like raytrace.js Color (3 fields), Ray and IntersectionInfo
// (3-4 fields): each iteration allocates six objects, links some of them, reads them back and drops them.
// One op = one object allocation; 6 per iteration, 100000 iterations.
function Color(r, g, b) { this.r = r; this.g = g; this.b = b; }
function Ray(x, depth, next) { this.x = x; this.depth = depth; this.next = next; }
function Hit(dist, color, ray, next) { this.dist = dist; this.color = color; this.ray = ray; this.next = next; }
function runIter() {
  var acc = 0, head = null;
  for (var i = 0; i < 100000; i++) {
    var c = new Color(i & 255, (i >> 3) & 255, (i >> 5) & 255);
    var r0 = new Ray(i, 0, null);
    var r1 = new Ray(c.r + c.g, 1, r0);
    var h0 = new Hit(c.b, c, r1, null);
    var h1 = new Hit(r0.x, c, r0, h0);
    head = new Hit(h1.dist + h0.dist, c, r1, h1);
    acc = (acc + head.dist + head.next.dist + head.next.next.ray.depth + head.color.g + head.ray.depth) | 0;
    head = null;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p12_small_object_alloc " + sum);
