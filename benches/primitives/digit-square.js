// Crypto, `bnpSquareTo`: a 40-digit number of 28-bit digits is squared, the upper half as doubled rows.
// One step is one digit row: its own square term, then the doubled am3 row above it with its carry.
var DV = 0x10000000, DM = 0xfffffff, T = 40;

// am3 as in Crypto: t[i..] times x, added into w[j..] with carry c; returns the carry.
function am3(t, i, x, w, j, c, n) {
  var xl = x & 0x3fff, xh = x >> 14;
  while (--n >= 0) {
    var l = t[i] & 0x3fff;
    var h = t[i++] >> 14;
    var m = xh * l + h * xl;
    l = xl * l + ((m & 0x3fff) << 14) + w[j] + c;
    c = (l >> 28) + (m >> 14) + xh * h;
    w[j++] = l & 0xfffffff;
  }
  return c;
}

// r = x^2 as in bnpSquareTo; x has t digits, r gets 2t digits.
function squareTo(x, t, r) {
  var i, c;
  for (i = 0; i < 2 * t; i++) r[i] = 0;
  for (i = 0; i < t - 1; i++) {
    c = am3(x, i, x[i], r, 2 * i, 0, 1);
    if ((r[i + t] += am3(x, i + 1, 2 * x[i], r, 2 * i + 1, c, t - i - 1)) >= DV) {
      r[i + t] -= DV;
      r[i + t + 1] = 1;
    }
  }
  r[2 * t - 1] += am3(x, i, x[i], r, 2 * i, 0, 1);
}

var x = [], r = [], sum = 0, rounds = +scriptArgs[1];
for (var q = 0; q < rounds; q++) {
  for (var i = 0; i < T; i++) x[i] = (i * 7654321 + q * 1234567 + 12345) & DM;
  squareTo(x, T, r);
  for (i = 0; i < 2 * T; i++) sum = (sum * 31 + r[i]) & DM;
}
console.log(sum);
