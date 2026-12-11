// OPS_PER_ITER=256000
// Primitive: raytrace.js's Class.create + Object.extend: a constructor's prototype is filled from a method table by
// `for (var p in src) dst[p] = src[p];` (once per runIter), then the copied methods (Vector.add, subtract,
// multiplyScalar, dot on small int vectors) are called in a hot loop. Isolates the for-in over a source object.
// One op = one copied method call. 64 vectors, 1000 rounds, 4 calls per vector per round.
function extend(dst, src) {
  for (var p in src) dst[p] = src[p];
  return dst;
}
function createClass(methods) {
  var ctor = function (x, y, z) {
    this.x = x;
    this.y = y;
    this.z = z;
  };
  extend(ctor.prototype, methods);
  return ctor;
}
var vectorMethods = {
  add: function (v) {
    return new this.constructor((this.x + v.x) & 0x7fff, (this.y + v.y) & 0x7fff, (this.z + v.z) & 0x7fff);
  },
  subtract: function (v) {
    return new this.constructor((this.x - v.x) & 0x7fff, (this.y - v.y) & 0x7fff, (this.z - v.z) & 0x7fff);
  },
  multiplyScalar: function (s) {
    return new this.constructor((this.x * s) & 0x7fff, (this.y * s) & 0x7fff, (this.z * s) & 0x7fff);
  },
  dot: function (v) {
    return (this.x * v.x + this.y * v.y + this.z * v.z) | 0;
  }
};
function runIter() {
  var Vector = createClass(vectorMethods);
  var pts = new Array(64);
  for (var i = 0; i < 64; i++) pts[i] = new Vector((i * 521 + 7) & 0x7fff, (i * 947 + 3) & 0x7fff, (i * 1543 + 11) & 0x7fff);
  var acc = 0;
  for (var r = 0; r < 1000; r++) {
    var k = (r & 1023) + 1;
    for (var j = 0; j < 64; j++) {
      var a = pts[j], b = pts[(j + 1) & 63];
      var s = a.add(b).multiplyScalar(k).subtract(b);
      pts[j] = s;
      acc = (acc + s.dot(a)) | 0;
    }
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p24_forin_extend " + sum);
