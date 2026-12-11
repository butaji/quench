// OPS_PER_ITER=384000
// Primitive: crypto.js BigInteger digit arrays. Digit arrays grow from `new Array()` by index stores (`a[i] = v` with
// i == a.length), then are read back by an am3-style multiply-accumulate row over 30-bit digits masked with
// & 0x3fffffff (bnpMultiplyTo's row loop). Isolates the element store into a growing array. One op = one am step.
var DM = 0x3fffffff;
var LIMBS = 40;
var REPS = 240;
function Bignum(array) {
  this.array = array;
}
Bignum.prototype.am = function (i, x, w, j, c, n) {
  var a = this.array, wa = w.array;
  while (--n >= 0) {
    var t = a[i++] * x + wa[j] + c;
    c = Math.floor(t / 0x40000000);
    wa[j++] = t & DM;
  }
  return c;
};
function growDigits(seed, count, mask) {
  var a = new Array();
  for (var i = 0; i < count; i++) {
    seed = (seed * 69069 + 1) | 0;
    a[i] = seed & mask;
  }
  return a;
}
function multiplyTo(x, ys, r) {
  var rd = r.array, n = x.array.length;
  for (var k = 0; k < 2 * n; k++) rd[k] = 0;
  for (var i = 0; i < ys.length; i++) rd[i + n] = x.am(0, ys[i], r, i, 0, n);
}
function runIter() {
  var x = new Bignum(growDigits(7, LIMBS, DM));
  var r = new Bignum(new Array());
  var chk = 0;
  for (var rep = 0; rep < REPS; rep++) {
    var ys = growDigits(11 + rep, LIMBS, 0x3fff);
    multiplyTo(x, ys, r);
    for (var k = 0; k < 2 * LIMBS; k++) chk = (chk * 31 + r.array[k]) | 0;
  }
  return chk;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p25_growing_store " + sum);
