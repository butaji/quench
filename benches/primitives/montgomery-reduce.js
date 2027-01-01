// Crypto, `montReduce`: a 80-digit number of 28-bit digits is reduced by a 40-digit modulus (no final subtract).
// One step is one digit: u0 from its low bits, then the modulus row added at that digit with carry into the next digit.
var DV = 0x10000000, DM = 0xfffffff, MT = 40, MP = 170607095;
var MPL = MP & 0x7fff, MPH = MP >> 15, UM = (1 << 13) - 1, MT2 = 2 * MT;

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

var M = [], X = [], sum = 0, rounds = +scriptArgs[1];
for (var k = 0; k < MT; k++) M[k] = (k * 7654321 + 12345) & DM;

for (var r = 0; r < rounds; r++) {
  for (k = 0; k < MT; k++) X[k] = (k * 1234567 + r * 7654321 + 89) & DM;
  for (k = MT; k < MT2 + 8; k++) X[k] = 0;
  var t = MT2 + 1;
  for (var i = 0; i < MT; i++) {
    var j = X[i] & 0x7fff;
    var u0 = (j * MPL + (((j * MPH + (X[i] >> 15) * MPL) & UM) << 15)) & DM;
    j = i + MT;
    X[j] += am3(M, 0, u0, X, i, 0, MT);
    while (X[j] >= DV) { X[j] -= DV; X[++j]++; }
  }
  t = MT2 + 8;
  while (t > 0 && X[t - 1] == 0) t--;
  for (k = MT; k < t; k++) sum = (sum * 31 + X[k]) & DM;
}
console.log(sum);
