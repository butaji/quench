// Crypto, `montReduce`: each digit of a long number gets a multiple of the modulus added, through `am` (one long number times one digit).
var BI_DB = 28, BI_DM = 0xfffffff, BI_DV = 1 << BI_DB;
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
function montReduce(m, x, mp) {
  var x_array = x.array, mt2 = 2 * m.t, um = (1 << (BI_DB - 15)) - 1;
  var mpl = mp & 0x7fff, mph = mp >> 15, i, j, u0;
  while (x.t <= mt2) x_array[x.t++] = 0;
  for (i = 0; i < m.t; ++i) {
    j = x_array[i] & 0x7fff;
    u0 = (j * mpl + (((j * mph + (x_array[i] >> 15) * mpl) & um) << 15)) & BI_DM;
    j = i + m.t;
    x_array[j] += am3(m, 0, u0, x, i, 0, m.t);
    while (x_array[j] >= BI_DV) { x_array[j] -= BI_DV; x_array[++j]++; }
  }
  for (i = 0; i < m.t; ++i) x_array[i] = x_array[i + m.t];
  x.t -= m.t;
}
function run(rounds) {
  var m = {array: [], t: 40}, x = {array: [], t: 40}, sum = 0, i;
  for (i = 0; i < 40; i++) {
    m.array[i] = (i * 7654321 + 12345) & BI_DM;
    x.array[i] = (i * 1234567 + 89) & BI_DM;
  }
  m.array[0] |= 1;
  for (var r = 0; r < rounds; r++) montReduce(m, x, 0x5a3c9e7);
  for (i = 0; i < x.t; i++) sum = (sum + x.array[i]) & BI_DM;
  return sum;
}
console.log(run(+scriptArgs[1]));
