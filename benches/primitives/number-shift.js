// Crypto, `bnpDRShiftTo`, `bnpLShiftTo` and `bnpRShiftTo`: a 40-digit number of 28-bit digits is shifted down 3 digits, left 45 bits and right 45 bits.
// One step is one digit moved by a shift; the result is clamped of top zero digits as in Crypto.
var DB = 28, DM = 0xfffffff, T = 40;

function clamp(a, t) {
  while (t > 0 && a[t - 1] == 0) t--;
  return t;
}

// r = this >> n*DB; returns the digit count.
function drShiftTo(a, t, n, r) {
  for (var i = n; i < t; ++i) r[i - n] = a[i];
  return Math.max(t - n, 0);
}

// r = this << n; returns the digit count.
function lShiftTo(a, t, n, r) {
  var bs = n % DB, cbs = DB - bs, bm = (1 << cbs) - 1;
  var ds = Math.floor(n / DB), c = 0, i;
  for (i = t - 1; i >= 0; --i) {
    r[i + ds + 1] = (a[i] >> cbs) | c;
    c = (a[i] & bm) << bs;
  }
  for (i = ds - 1; i >= 0; --i) r[i] = 0;
  r[ds] = c;
  return clamp(r, t + ds + 1);
}

// r = this >> n; returns the digit count.
function rShiftTo(a, t, n, r) {
  var ds = Math.floor(n / DB);
  if (ds >= t) return 0;
  var bs = n % DB, cbs = DB - bs, bm = (1 << bs) - 1;
  r[0] = a[ds] >> bs;
  for (var i = ds + 1; i < t; ++i) {
    r[i - ds - 1] |= (a[i] & bm) << cbs;
    r[i - ds] = a[i] >> bs;
  }
  return clamp(r, t - ds);
}

var a = [], d = [], l = [], s = [], sum = 0, rounds = +scriptArgs[1];
for (var q = 0; q < rounds; q++) {
  for (var i = 0; i < T; i++) a[i] = (i * 7654321 + q * 1234567 + 12345) & DM;
  if (q % 2 == 1) a[T - 1] = 0;
  var ta = clamp(a, T);
  var td = drShiftTo(a, ta, 3, d);
  var tl = lShiftTo(a, ta, 45, l);
  var ts = rShiftTo(a, ta, 45, s);
  for (i = 0; i < td; i++) sum = (sum * 31 + d[i]) & DM;
  for (i = 0; i < tl; i++) sum = (sum * 31 + l[i]) & DM;
  for (i = 0; i < ts; i++) sum = (sum * 31 + s[i]) & DM;
}
console.log(sum);
