// OPS_PER_ITER=1066400
// Primitive: crypto.js BigInteger limb shifts and subtraction (bnpLShiftTo, bnpRShiftTo, bnpSubTo, clamp)
// over int arrays of 28-bit limbs (DB=28, DM, DV). One op = one limb step of a shift, subtract or checksum fold.
var BI_DB = 28;
var BI_DM = ((1 << BI_DB) - 1);
var BI_DV = (1 << BI_DB);
var BI_T = 32;
var BI_ROUNDS = 8000;
function Big(t) { this.array = new Array(64); this.t = t; this.s = 0; }
Big.prototype.clamp = function () {
  var c = this.s & BI_DM;
  while (this.t > 0 && this.array[this.t - 1] == c) --this.t;
};
Big.prototype.lShiftTo = function (n, r) {
  var this_array = this.array;
  var r_array = r.array;
  var bs = n % BI_DB;
  var cbs = BI_DB - bs;
  var bm = (1 << cbs) - 1;
  var ds = Math.floor(n / BI_DB), c = (this.s << bs) & BI_DM, i;
  for (i = this.t - 1; i >= 0; --i) {
    r_array[i + ds + 1] = (this_array[i] >> cbs) | c;
    c = (this_array[i] & bm) << bs;
  }
  for (i = ds - 1; i >= 0; --i) r_array[i] = 0;
  r_array[ds] = c;
  r.t = this.t + ds + 1;
  r.s = this.s;
  r.clamp();
};
Big.prototype.rShiftTo = function (n, r) {
  var this_array = this.array;
  var r_array = r.array;
  r.s = this.s;
  var ds = Math.floor(n / BI_DB);
  if (ds >= this.t) { r.t = 0; return; }
  var bs = n % BI_DB;
  var cbs = BI_DB - bs;
  var bm = (1 << bs) - 1;
  r_array[0] = this_array[ds] >> bs;
  for (var i = ds + 1; i < this.t; ++i) {
    r_array[i - ds - 1] |= (this_array[i] & bm) << cbs;
    r_array[i - ds] = this_array[i] >> bs;
  }
  if (bs > 0) r_array[this.t - ds - 1] |= (this.s & bm) << cbs;
  r.t = this.t - ds;
  r.clamp();
};
Big.prototype.subTo = function (a, r) {
  var this_array = this.array;
  var r_array = r.array;
  var a_array = a.array;
  var i = 0, c = 0, m = Math.min(a.t, this.t);
  while (i < m) {
    c += this_array[i] - a_array[i];
    r_array[i++] = c & BI_DM;
    c >>= BI_DB;
  }
  if (a.t < this.t) {
    c -= a.s;
    while (i < this.t) {
      c += this_array[i];
      r_array[i++] = c & BI_DM;
      c >>= BI_DB;
    }
    c += this.s;
  } else {
    c += this.s;
    while (i < a.t) {
      c -= a_array[i];
      r_array[i++] = c & BI_DM;
      c >>= BI_DB;
    }
    c -= a.s;
  }
  r.s = (c < 0) ? -1 : 0;
  if (c < -1) r_array[i++] = BI_DV + c;
  else if (c > 0) r_array[i++] = c;
  r.t = i;
  r.clamp();
};
function runIter() {
  var x = new Big(BI_T), tmp = new Big(0), y = new Big(0), z = new Big(0);
  for (var i = 0; i < BI_T; i++) x.array[i] = (i * 40503 + 12345) & BI_DM;
  var acc = 0;
  for (var round = 0; round < BI_ROUNDS; round++) {
    var n = (round * 7 + 3) % 200;
    var m = (round * 11 + 5) % 200;
    x.lShiftTo(n, tmp);
    tmp.rShiftTo(m, y);
    y.subTo(x, z);
    for (var k = 0; k < z.t; k++) acc = (acc * 31 + z.array[k]) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p10_bignum_shift " + sum);
