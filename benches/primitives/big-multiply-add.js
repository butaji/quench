// Crypto, `am3`: one long number times one digit of 28 bits, added to another long number.
function am3(self, i, x, w, j, c, n) {
  var t = self.array, w_array = w.array;
  var xl = x & 0x3fff, xh = x >> 14;
  while (--n >= 0) {
    var l = t[i] & 0x3fff;
    var h = t[i++] >> 14;
    var m = xh * l + h * xl;
    l = xl * l + ((m & 0x3fff) << 14) + w_array[j] + c;
    c = (l >> 28) + (m >> 14) + xh * h;
    w_array[j++] = l & 0xfffffff;
  }
  return c;
}
var a = {array: []}, b = {array: []}, sum = 0, rounds = +scriptArgs[1];
for (var i = 0; i < 40; i++) {
  a.array[i] = (i * 7654321 + 12345) & 0xfffffff;
  b.array[i] = 0;
}
for (var r = 0; r < rounds; r++) sum = (sum + am3(a, 0, (r * 1234567 + 89) & 0xfffffff, b, 0, 0, 40)) & 0xfffffff;
console.log(sum);
