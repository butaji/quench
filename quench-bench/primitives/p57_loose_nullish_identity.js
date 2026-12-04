// OPS_PER_ITER=64
// Primitive: x is a class instance or null (a union-or-null local, and a field holding one), and each call compares it with
// `void 0` and `null` loosely and strictly, as a value (`var e = x == void 0`) and as a jump (`if (x == void 0)`). Loose `==`
// holds for null and undefined, so `x == void 0` is true exactly where x is null; an identity compare of the two words
// answers false there. One op = one step(k), 64 per pass.
class A { constructor(v) { this.v = v; } }
class B { constructor(v) { this.v = v; } }
var holder = { f: null };
function step(k) {
  var x = (k & 1) ? null : (k & 2 ? new A(k) : new B(k));
  holder.f = (k & 4) ? null : x;
  var r = 0;
  var e = x == void 0;
  var ne = x != void 0;
  r += e * 32 + ne * 64;
  if (x == void 0) r += 1;
  if (x != void 0) r += 2;
  if (x == null) r += 4;
  if (x === null) r += 8;
  if (x === void 0) r += 16;
  var g = holder.f;
  if (g == void 0) r += 128;
  if (g === null) r += 256;
  return r;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) {
  for (var k = 0; k < 64; k++) sum = (sum + step(k)) | 0;
}
console.log("p57_loose_nullish_identity " + sum);
