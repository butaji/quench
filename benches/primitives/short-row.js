// Crypto, `bnpSquareTo`: `x.am(i, x[i], r, 2 * i, 0, 1)`, the method called for a row of one digit, as three of five calls are. One step: one call.
function Big() { this.array = []; }
Big.prototype.am = function (i, x, w, j, c, n) {
  var this_array = this.array, w_array = w.array;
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
};
var a = new Big(), b = new Big(), sum = 0, rounds = +scriptArgs[1];
for (var k = 0; k < 40; k++) {
  a.array[k] = (k * 7654321 + 12345) & 0xfffffff;
  b.array[k] = 0;
}
for (var r = 0; r < rounds; r++)
  for (var i = 0; i < 40; i++) sum = (sum + a.am(i, a.array[i], b, i, 0, 1)) & 0xfffffff;
console.log(sum);
