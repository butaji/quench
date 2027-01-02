// Crypto, `bnpDivRemTo`: the next quotient digit guessed with fractions from the two highest digits. One step: one guess.
var DM = 0xfffffff, T = 40, FV = 4503599627370496;

function guess(r_array, y0, d1, d2, e) {
  var i = T + 1, sum = 0;
  while (i > 1) {
    var qd = (r_array[--i] == y0) ? DM : Math.floor(r_array[i] * d1 + (r_array[i - 1] + e) * d2);
    sum = (sum + qd) & DM;
  }
  return sum;
}

var r = [], sum = 0, rounds = +scriptArgs[1];
var y0 = 0xfedcba9, yt = y0 * (1 << 24) + 0x123456, d1 = FV / yt, d2 = (1 << 24) / yt, e = 1 << 4;
for (var i = 0; i <= T; i++) r[i] = (i * 7654321 + 12345) & DM;
for (var k = 0; k < rounds; k++) {
  r[k % T] = (k * 1234567) & DM;
  sum = (sum + guess(r, y0, d1, d2, e)) & DM;
}
console.log(sum);
