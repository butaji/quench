// OPS_PER_ITER=960000
// Primitive: crypto.js's am3 (28-bit limb multiply-accumulate, setupEngine(am3, 28)) driving a 40x40-limb bignum
// product with bnpMultiplyTo's row loop. One op = one am3 inner limb step: 1600 per product, 600 products per iteration.
var dbits = 28;
var BI_DM = (1 << dbits) - 1;
var LIMBS = 40;
var REPS = 600;
function am3(i, x, w, j, c, n) {
  var this_array = this.array;
  var w_array = w.array;
  var xl = x & 0x3fff, xh = x >> 14;
  while (--n >= 0) {
    var l = this_array[i] & 0x3fff;
    var h = this_array[i++] >> 14;
    var m = xh * l + h * xl;
    l = xl * l + ((m & 0x3fff) << 14) + w_array[j] + c;
    c = (l >> 28) + (m >> 14) + xh * h;
    w_array[j++] = l & 0xfffffff;
  }
  return c;
}
function Bignum(array) {
  this.array = array;
}
Bignum.prototype.am = am3;
function limbs(seed) {
  var a = new Array(LIMBS);
  for (var i = 0; i < LIMBS; i++) {
    seed = (seed * 16807) % 2147483647;
    a[i] = seed & BI_DM;
  }
  return a;
}
function multiplyTo(a, b, r) {
  var r_array = r.array, y_array = b.array;
  for (var k = 0; k < 2 * LIMBS; k++) r_array[k] = 0;
  for (var i = 0; i < LIMBS; ++i) r_array[i + LIMBS] = a.am(0, y_array[i], r, i, 0, LIMBS);
}
function runIter() {
  var x = new Bignum(limbs(7)), y = new Bignum(limbs(11)), r = new Bignum(new Array(2 * LIMBS));
  var chk = 0;
  for (var rep = 0; rep < REPS; rep++) {
    y.array[0] = (y.array[0] + rep) & BI_DM;
    multiplyTo(x, y, r);
    for (var k = 0; k < 2 * LIMBS; k++) chk = (chk * 31 + r.array[k]) | 0;
  }
  return chk;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p9_int32_am3 " + sum);
